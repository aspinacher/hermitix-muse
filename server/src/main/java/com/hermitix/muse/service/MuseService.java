package com.hermitix.muse.service;

import com.fasterxml.jackson.core.type.TypeReference;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.SerializationFeature;
import com.fasterxml.jackson.datatype.jsr310.JavaTimeModule;
import com.hermitix.muse.mapper.MuseDrawMapper;
import com.hermitix.muse.mapper.MuseMaterialMapper;
import com.hermitix.muse.model.MuseCategory;
import com.hermitix.muse.model.MuseDraw;
import com.hermitix.muse.model.MuseDrawGroup;
import com.hermitix.muse.model.MuseDrawRequest;
import com.hermitix.muse.model.MuseDrawResult;
import com.hermitix.muse.model.MuseMaterial;
import com.hermitix.muse.model.MuseMaterialInput;

import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.security.SecureRandom;
import java.sql.SQLException;
import java.time.Duration;
import java.time.Instant;
import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.HashSet;
import java.util.HexFormat;
import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Random;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.CompletionException;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.random.RandomGenerator;

public final class MuseService implements AutoCloseable {
    private static final Duration ONLINE_CACHE_TTL = Duration.ofHours(6);
    /** 联网刷新时间戳缓存容量上限：键为「分类|关键词」，关键词来自用户输入，必须防无界增长。 */
    static final int REFRESH_CACHE_CAP = 256;
    public static final String DRAW_ALGORITHM = "java-random-v1";
    private final MuseRepository repository;
    private final MuseOnlineProvider online;
    private final RandomGenerator entropy;
    private final ObjectMapper json;
    private final ExecutorService executor;
    final Map<String, Instant> refreshTimes = new LinkedHashMap<>(16, 0.75f, true);

    public MuseService(MuseRepository repository) { this(repository, new WikipediaMaterialProvider(), new SecureRandom()); }
    public MuseService(MuseRepository repository, MuseOnlineProvider online, RandomGenerator entropy) {
        this(repository, online, entropy, new ObjectMapper().registerModule(new JavaTimeModule())
                .disable(SerializationFeature.WRITE_DATES_AS_TIMESTAMPS));
    }
    MuseService(MuseRepository repository, MuseOnlineProvider online, RandomGenerator entropy, ObjectMapper json) {
        this.repository = repository;
        this.online = online;
        this.entropy = entropy;
        this.json = json;
        this.executor = Executors.newVirtualThreadPerTaskExecutor();
    }

    public List<Map<String, Object>> categories() { return categories("local"); }
    public List<Map<String, Object>> categories(String userId) {
        String owner = normalizeUser(userId);
        List<Map<String, Object>> result = new ArrayList<>();
        for (MuseCategory category : MuseCategory.values()) {
            Map<String, Object> item = new LinkedHashMap<>();
            item.put("id", category.id());
            item.put("label", category.label());
            item.put("description", category.description());
            item.put("icon", category.icon());
            item.put("query", category.searchQuery());
            item.put("cachedCount", repository.mapper(MuseMaterialMapper.class).countAccessible(category.id(), owner));
            item.put("builtinCount", MuseSeedCatalog.size(category));
            result.add(item);
        }
        return result;
    }

    public List<MuseMaterial> materials(String categoryId, String query, int limit) {
        return materials(categoryId, query, limit, "local");
    }
    public List<MuseMaterial> materials(String categoryId, String query, int limit, String userId) {
        String owner = normalizeUser(userId);
        MuseCategory category = MuseCategory.fromId(categoryId);
        String needle = query == null ? "" : query.trim().toLowerCase(Locale.ROOT);
        int capped = Math.max(1, Math.min(200, limit));
        return allMaterials(category, owner).stream()
                .filter(item -> needle.isEmpty() || (item.getName() + " " + item.getSummary() + " " + item.getTags())
                        .toLowerCase(Locale.ROOT).contains(needle))
                .limit(capped).toList();
    }

    public MuseMaterial createMaterial(MuseMaterialInput input, String userId) {
        String owner = normalizeUser(userId);
        MuseMaterial material = validatedMaterial(input, owner);
        material.setId(UUID.randomUUID().toString());
        material.setSource("custom");
        material.setCreatedAt(LocalDateTime.now());
        material.setUpdatedAt(material.getCreatedAt());
        ensureUniqueName(material, null, owner);
        try {
            repository.mapper(MuseMaterialMapper.class).insert(material);
        } catch (RuntimeException failure) {
            // 前置同名校验与写入之间存在竞态窗口（或多个用户共用唯一键）：撞键一律转成客户端错误，不冒泡成 500
            if (isDuplicateKey(failure)) throw new IllegalArgumentException("同一分类已存在同名素材: " + material.getName());
            throw failure;
        }
        return material;
    }

    public MuseMaterial updateMaterial(String id, MuseMaterialInput input, String userId) {
        String owner = normalizeUser(userId);
        MuseMaterialMapper mapper = repository.mapper(MuseMaterialMapper.class);
        MuseMaterial existing = requireCustomMaterial(id, owner);
        MuseMaterial updated = validatedMaterial(input, owner);
        updated.setId(existing.getId());
        updated.setSource("custom");
        updated.setCreatedAt(existing.getCreatedAt());
        updated.setUpdatedAt(LocalDateTime.now());
        ensureUniqueName(updated, existing.getId(), owner);
        int affected;
        try { affected = mapper.updateCustom(updated); }
        catch (RuntimeException failure) {
            if (isDuplicateKey(failure)) throw new IllegalArgumentException("同一分类已存在同名素材: " + updated.getName());
            throw failure;
        }
        if (affected != 1) throw new IllegalArgumentException("自定义素材不存在或无权修改: " + id);
        return updated;
    }

    public void deleteMaterial(String id, String userId) {
        String owner = normalizeUser(userId);
        requireCustomMaterial(id, owner);
        if (repository.mapper(MuseMaterialMapper.class).deleteCustom(id, owner) != 1) {
            throw new IllegalArgumentException("自定义素材不存在或无权删除: " + id);
        }
    }

    public Map<String, Object> refresh(List<String> categoryIds, String query, int limit) {
        List<MuseCategory> categories = categoryIds == null || categoryIds.isEmpty()
                ? List.of(MuseCategory.values()) : validateCategories(categoryIds);
        String cleanQuery = normalizeQuery(query);
        int capped = Math.max(1, Math.min(20, limit));
        List<RefreshOutcome> outcomes = refreshInParallel(categories, cleanQuery, capped, true);
        List<Map<String, Object>> details = new ArrayList<>();
        List<String> warnings = new ArrayList<>();
        int stored = 0;
        for (RefreshOutcome outcome : outcomes) {
            if (outcome.warning() != null) warnings.add(outcome.warning());
            stored += outcome.stored();
            Map<String, Object> detail = new LinkedHashMap<>();
            detail.put("category", outcome.category().id());
            detail.put("fetched", outcome.fetched());
            detail.put("stored", outcome.stored());
            details.add(detail);
        }
        Map<String, Object> result = new LinkedHashMap<>();
        result.put("categories", details);
        result.put("refreshedCount", stored);
        result.put("warnings", warnings);
        return result;
    }

    public MuseDrawResult draw(MuseDrawRequest request, String userId) {
        if (request == null) throw new IllegalArgumentException("请求体不能为空");
        String owner = normalizeUser(userId);
        List<MuseCategory> categories = validateCategories(request.categories());
        if (request.count() < 1 || request.count() > 20) throw new IllegalArgumentException("组合数量必须在 1～20 之间");
        String format = request.format() == null || request.format().isBlank() ? "markdown" : request.format().trim().toLowerCase(Locale.ROOT);
        if (!Set.of("markdown", "json", "text").contains(format)) throw new IllegalArgumentException("输出格式仅支持 markdown、json、text");
        String query = normalizeQuery(request.query());
        List<String> warnings = new ArrayList<>();
        if (request.online()) {
            for (RefreshOutcome outcome : refreshInParallel(categories, query, Math.max(12, request.count()), false)) {
                if (outcome.warning() != null) warnings.add(outcome.warning());
            }
        }

        long seed = request.seed() == null ? entropy.nextLong() : request.seed();
        RandomGenerator random = new Random(seed);
        Map<String, List<MuseMaterial>> pools = new LinkedHashMap<>();
        Map<String, List<MuseMaterial>> selected = new LinkedHashMap<>();
        for (MuseCategory category : categories) {
            List<MuseMaterial> pool = new ArrayList<>(allMaterials(category, owner));
            pool.sort(Comparator.comparing(MuseMaterial::getId));
            if (pool.size() < request.count()) {
                throw new IllegalArgumentException("分类「" + category.label() + "」当前只有 " + pool.size()
                        + " 张素材，无法无重复抽取 " + request.count() + " 轮；请减少数量或开启联网补全");
            }
            pools.put(category.id(), List.copyOf(pool));
            List<MuseMaterial> shuffled = new ArrayList<>(pool);
            shuffle(shuffled, random);
            selected.put(category.id(), new ArrayList<>(shuffled.subList(0, request.count())));
        }
        String fingerprint = catalogFingerprint(categories, pools);
        List<MuseDrawGroup> groups = new ArrayList<>();
        for (int index = 0; index < request.count(); index++) {
            List<MuseMaterial> items = new ArrayList<>();
            for (MuseCategory category : categories) items.add(selected.get(category.id()).get(index));
            groups.add(new MuseDrawGroup(index + 1, List.copyOf(items)));
        }
        String id = UUID.randomUUID().toString();
        String content = MuseFormatter.render(id, groups, format, json);
        LocalDateTime createdAt = LocalDateTime.now();
        MuseDraw history = new MuseDraw();
        history.setId(id);
        history.setUserId(owner);
        history.setCategoriesJson(writeJson(categories.stream().map(MuseCategory::id).toList()));
        history.setGroupsJson(writeJson(groups));
        history.setFormat(format);
        history.setContent(content);
        history.setSeed(seed);
        history.setFavorite(false);
        history.setAlgorithm(DRAW_ALGORITHM);
        history.setCatalogFingerprint(fingerprint);
        history.setCreatedAt(createdAt);
        repository.mapper(MuseDrawMapper.class).insert(history);
        return new MuseDrawResult(id, groups, format, content, List.copyOf(warnings), createdAt, seed,
                false, null, DRAW_ALGORITHM, fingerprint);
    }

    public List<Map<String, Object>> history(String userId, int limit) { return history(userId, limit, false); }
    public List<Map<String, Object>> history(String userId, int limit, boolean favoriteOnly) {
        String owner = normalizeUser(userId);
        int capped = Math.max(1, Math.min(100, limit));
        List<Map<String, Object>> result = new ArrayList<>();
        for (MuseDraw draw : repository.mapper(MuseDrawMapper.class).listByUser(owner, capped, favoriteOnly)) {
            result.add(historyApi(draw));
        }
        return result;
    }

    public Map<String, Object> historyItem(String id, String userId) {
        return historyApi(requireHistory(id, normalizeUser(userId)));
    }

    public Map<String, Object> updateHistory(String id, String userId, Boolean favorite, String note) {
        String owner = normalizeUser(userId);
        if (favorite == null && note == null) throw new IllegalArgumentException("至少提供 favorite 或 note 中的一项");
        MuseDraw existing = requireHistory(id, owner);
        if (favorite != null) existing.setFavorite(favorite);
        if (note != null) {
            String clean = note.trim();
            if (clean.length() > 500) throw new IllegalArgumentException("历史备注最多 500 个字符");
            existing.setNote(clean.isEmpty() ? null : clean);
        }
        if (repository.mapper(MuseDrawMapper.class).updateFavorite(existing) != 1) {
            throw new IllegalArgumentException("抽卡历史不存在或无权修改: " + id);
        }
        return historyApi(requireHistory(id, owner));
    }

    public void deleteHistory(String id, String userId) {
        String owner = normalizeUser(userId);
        requireHistory(id, owner);
        if (repository.mapper(MuseDrawMapper.class).deleteById(id, owner) != 1) {
            throw new IllegalArgumentException("抽卡历史不存在或无权删除: " + id);
        }
    }

    private Map<String, Object> historyApi(MuseDraw draw) {
        Map<String, Object> item = new LinkedHashMap<>();
        item.put("id", draw.getId());
        item.put("categories", readJson(draw.getCategoriesJson()));
        item.put("groups", readJson(draw.getGroupsJson()));
        item.put("format", draw.getFormat());
        item.put("content", draw.getContent());
        item.put("seed", draw.getSeed());
        item.put("favorite", draw.isFavorite());
        item.put("note", draw.getNote());
        item.put("algorithm", draw.getAlgorithm());
        item.put("catalogFingerprint", draw.getCatalogFingerprint());
        item.put("createdAt", draw.getCreatedAt());
        return item;
    }

    private MuseDraw requireHistory(String id, String userId) {
        if (id == null || id.isBlank()) throw new IllegalArgumentException("历史 ID 不能为空");
        MuseDraw draw = repository.mapper(MuseDrawMapper.class).findById(id, userId);
        if (draw == null) throw new IllegalArgumentException("抽卡历史不存在或无权访问: " + id);
        return draw;
    }

    private MuseMaterial requireCustomMaterial(String id, String owner) {
        if (id == null || id.isBlank()) throw new IllegalArgumentException("素材 ID 不能为空");
        MuseMaterial material = repository.mapper(MuseMaterialMapper.class).findById(id);
        if (material == null || !"custom".equals(material.getSource()) || !owner.equals(material.getOwnerUserId())) {
            throw new IllegalArgumentException("自定义素材不存在或无权访问: " + id);
        }
        return material;
    }

    private MuseMaterial validatedMaterial(MuseMaterialInput input, String owner) {
        if (input == null) throw new IllegalArgumentException("素材请求不能为空");
        MuseCategory category = MuseCategory.fromId(input.category());
        String name = input.name() == null ? "" : input.name().trim();
        String summary = input.summary() == null ? "" : input.summary().trim();
        if (name.isEmpty() || name.length() > 120) throw new IllegalArgumentException("素材名称必须为 1～120 个字符");
        if (summary.length() < 20 || summary.length() > 2000) throw new IllegalArgumentException("素材描述必须为 20～2000 个字符");
        List<String> tags = input.tags() == null ? List.of() : input.tags();
        if (tags.size() > 8) throw new IllegalArgumentException("素材标签最多 8 个");
        List<String> cleanTags = new ArrayList<>();
        Set<String> unique = new HashSet<>();
        for (String raw : tags) {
            String tag = raw == null ? "" : raw.trim();
            if (tag.isEmpty() || tag.length() > 24 || tag.contains(",") || tag.contains("\n") || tag.contains("\r")) {
                throw new IllegalArgumentException("每个标签必须为 1～24 个字符，且不能包含逗号或换行");
            }
            if (unique.add(tag.toLowerCase(Locale.ROOT))) cleanTags.add(tag);
        }
        MuseMaterial material = new MuseMaterial();
        material.setCategory(category.id());
        material.setName(name);
        material.setSummary(summary);
        material.setTags(String.join(",", cleanTags));
        material.setOwnerUserId(owner);
        return material;
    }

    private void ensureUniqueName(MuseMaterial candidate, String excludedId, String owner) {
        MuseCategory category = MuseCategory.fromId(candidate.getCategory());
        boolean duplicate = allMaterials(category, owner).stream().anyMatch(item ->
                !item.getId().equals(excludedId) && item.getName().equalsIgnoreCase(candidate.getName()));
        if (duplicate) throw new IllegalArgumentException("同一分类已存在同名素材: " + candidate.getName());
    }

    List<MuseMaterial> allMaterials(MuseCategory category, String owner) {
        Map<String, MuseMaterial> unique = new LinkedHashMap<>();
        for (MuseMaterial item : MuseSeedCatalog.of(category)) unique.put(item.getName().toLowerCase(Locale.ROOT), item);
        for (MuseMaterial item : repository.mapper(MuseMaterialMapper.class).listAccessibleAll(category.id(), owner)) {
            unique.putIfAbsent(item.getName().toLowerCase(Locale.ROOT), item);
        }
        return new ArrayList<>(unique.values());
    }

    private List<RefreshOutcome> refreshInParallel(List<MuseCategory> categories, String query, int limit, boolean force) {
        List<CompletableFuture<RefreshOutcome>> futures = categories.stream().map(category -> CompletableFuture.supplyAsync(
                () -> refreshOne(category, query, limit, force), executor)).toList();
        try {
            return futures.stream().map(CompletableFuture::join).toList();
        } catch (CompletionException failure) {
            if (failure.getCause() instanceof RuntimeException runtime) throw runtime;
            throw failure;
        }
    }

    private RefreshOutcome refreshOne(MuseCategory category, String query, int limit, boolean force) {
        String cacheKey = category.id() + "|" + query;
        Instant last = lastRefresh(cacheKey);
        if (!force && last != null && Duration.between(last, Instant.now()).compareTo(ONLINE_CACHE_TTL) < 0) {
            return new RefreshOutcome(category, 0, 0, null);
        }
        List<MuseMaterial> fetched;
        try {
            fetched = online.search(category, query, limit);
        } catch (RuntimeException failure) {
            return new RefreshOutcome(category, 0, 0, "「" + category.label() + "」联网补全失败，已使用本地素材：" + safeMessage(failure));
        }
        int stored = 0;
        for (MuseMaterial item : fetched) {
            if (item == null || item.getName() == null || item.getName().isBlank() || item.getSummary() == null || item.getSummary().isBlank()) continue;
            try {
                item.setCategory(category.id());
                item.setName(item.getName().trim());
                if (item.getName().length() > 255) continue;
                if (item.getSource() == null || item.getSource().isBlank()) item.setSource("online");
                if (item.getId() == null || item.getId().isBlank()) {
                    item.setId(UUID.nameUUIDFromBytes((item.getSource() + ":" + category.id() + ":" + item.getName())
                            .getBytes(StandardCharsets.UTF_8)).toString());
                }
                item.setOwnerUserId("");
                item.setCreatedAt(LocalDateTime.now());
                if (repository.mapper(MuseMaterialMapper.class).findByCategoryAndName(category.id(), item.getName()) == null) {
                    stored += repository.mapper(MuseMaterialMapper.class).insert(item);
                }
            } catch (RuntimeException failure) {
                if (isDuplicateKey(failure)) continue;
                throw new IllegalStateException("素材缓存写入失败（分类「" + category.label() + "」）：" + safeMessage(failure), failure);
            }
        }
        rememberRefresh(cacheKey, Instant.now());
        return new RefreshOutcome(category, fetched.size(), stored, null);
    }

    private Instant lastRefresh(String key) {
        synchronized (refreshTimes) { return refreshTimes.get(key); }
    }
    private void rememberRefresh(String key, Instant when) {
        synchronized (refreshTimes) {
            refreshTimes.put(key, when);
            while (refreshTimes.size() > REFRESH_CACHE_CAP) {
                Iterator<String> eldest = refreshTimes.keySet().iterator();
                eldest.next();
                eldest.remove();
            }
        }
    }

    private static boolean isDuplicateKey(RuntimeException failure) {
        Throwable cursor = failure;
        while (cursor != null) {
            if (cursor instanceof SQLException sql) {
                String state = sql.getSQLState();
                if ("23000".equals(state) || "23505".equals(state) || sql.getErrorCode() == 1062) return true;
            }
            String message = cursor.getMessage() == null ? "" : cursor.getMessage().toLowerCase(Locale.ROOT);
            if (message.contains("duplicate entry") || message.contains("duplicate key") || message.contains("unique index")) return true;
            cursor = cursor.getCause();
        }
        return false;
    }

    private static String catalogFingerprint(List<MuseCategory> categories, Map<String, List<MuseMaterial>> pools) {
        try {
            MessageDigest digest = MessageDigest.getInstance("SHA-256");
            for (MuseCategory category : categories) {
                digest.update(category.id().getBytes(StandardCharsets.UTF_8));
                for (MuseMaterial item : pools.get(category.id())) {
                    updateDigest(digest, item.getId());
                    updateDigest(digest, item.getName());
                    updateDigest(digest, item.getSummary());
                    updateDigest(digest, item.getTags());
                    updateDigest(digest, item.getSource());
                    updateDigest(digest, item.getSourceUrl());
                    updateDigest(digest, item.getUpdatedAt() == null ? "" : item.getUpdatedAt().toString());
                }
            }
            return HexFormat.of().formatHex(digest.digest());
        } catch (java.security.NoSuchAlgorithmException impossible) {
            throw new IllegalStateException(impossible);
        }
    }
    private static void updateDigest(MessageDigest digest, String value) {
        digest.update(value == null ? new byte[]{0} : value.getBytes(StandardCharsets.UTF_8));
        digest.update((byte) 31);
    }
    private static List<MuseCategory> validateCategories(List<String> ids) {
        if (ids == null || ids.isEmpty() || ids.size() > 8) throw new IllegalArgumentException("请选择 1～8 个素材分类");
        Set<String> unique = new HashSet<>();
        List<MuseCategory> result = new ArrayList<>();
        for (String id : ids) {
            if (id == null || !unique.add(id)) throw new IllegalArgumentException("分类不能为空或重复");
            result.add(MuseCategory.fromId(id));
        }
        return result;
    }
    private static String normalizeQuery(String query) {
        if (query == null) return "";
        String clean = query.trim();
        if (clean.length() > 80) throw new IllegalArgumentException("联网检索关键词最多 80 个字符");
        return clean;
    }
    private static String normalizeUser(String userId) {
        if (userId == null || userId.isBlank()) return "local";
        String clean = userId.trim();
        if (clean.length() > 64) throw new IllegalArgumentException("用户 ID 最多 64 个字符");
        return clean;
    }
    private static String safeMessage(RuntimeException failure) {
        String message = failure.getMessage() == null ? failure.getClass().getSimpleName() : failure.getMessage();
        return message.length() > 160 ? message.substring(0, 160) : message;
    }
    private static void shuffle(List<MuseMaterial> items, RandomGenerator random) {
        for (int index = items.size() - 1; index > 0; index--) {
            int other = random.nextInt(index + 1);
            MuseMaterial swap = items.get(index);
            items.set(index, items.get(other));
            items.set(other, swap);
        }
    }
    private String writeJson(Object value) {
        try { return json.writeValueAsString(value); }
        catch (Exception failure) { throw new IllegalStateException("抽卡历史序列化失败", failure); }
    }
    private Object readJson(String value) {
        try { return json.readValue(value, new TypeReference<Object>() { }); }
        catch (Exception failure) { throw new IllegalStateException("抽卡历史解析失败", failure); }
    }
    @Override public void close() { executor.shutdownNow(); }
    private record RefreshOutcome(MuseCategory category, int fetched, int stored, String warning) { }
}
