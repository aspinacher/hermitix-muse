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

/**
 * 抽卡与素材/历史管理。0.3.0 起完全数据库驱动：分类来自 muse_category，素材池来自 muse_material，
 * 业务上限来自 muse_setting（每次操作读取当前值，直接改库立即生效）；不再使用静态种子文件。
 */
public final class MuseService implements AutoCloseable {
    /** 联网刷新时间戳缓存容量上限：键为「分类|关键词」，关键词来自用户输入，必须防无界增长。 */
    static final int REFRESH_CACHE_CAP = 256;
    public static final String DRAW_ALGORITHM = "java-random-v1";
    private final MuseRepository repository;
    private final MuseRuntimeCatalog catalog;
    private final MuseOnlineProvider online;
    private final MuseGenerationService generation;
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
        this.catalog = new MuseRuntimeCatalog(repository);
        this.online = online;
        this.entropy = entropy;
        this.json = json;
        this.generation = new MuseGenerationService(repository);
        this.executor = Executors.newVirtualThreadPerTaskExecutor();
    }

    public List<Map<String, Object>> categories() { return categories("local"); }
    public List<Map<String, Object>> categories(String userId) {
        String owner = normalizeUser(userId);
        List<Map<String, Object>> result = new ArrayList<>();
        for (MuseCategory category : catalog.categories()) {
            Map<String, Object> item = new LinkedHashMap<>();
            item.put("id", category.id());
            item.put("label", category.label());
            item.put("description", category.description());
            item.put("icon", category.icon());
            item.put("query", category.searchQuery());
            item.put("cachedCount", repository.mapper(MuseMaterialMapper.class).countAccessible(category.id(), owner));
            item.put("builtinCount", repository.mapper(MuseMaterialMapper.class).countBuiltin(category.id()));
            item.put("contentKind", category.contentKind());
            result.add(item);
        }
        return result;
    }

    /** 桌面端启动元数据：数据库分类列表 + 全部业务配置（键 → 当前值）。 */
    public Map<String, Object> bootstrap(String userId) {
        normalizeUser(userId);
        Map<String, Object> result = new LinkedHashMap<>();
        result.put("categories", categories(userId));
        result.put("settings", catalog.settings());
        return result;
    }

    public List<MuseMaterial> materials(String categoryId, String query, int limit) {
        return materials(categoryId, query, limit, "local");
    }
    public List<MuseMaterial> materials(String categoryId, String query, int limit, String userId) {
        String owner = normalizeUser(userId);
        MuseCategory category = catalog.category(categoryId);
        String needle = query == null ? "" : query.trim().toLowerCase(Locale.ROOT);
        int capped = Math.max(1, Math.min(setting("materials.search.limit.max"), limit));
        return allMaterials(category.id(), owner).stream()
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
            // 前置同名校验与写入之间存在竞态窗口（或唯一键并发拦截）：撞键一律转成客户端错误，不冒泡成 500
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
                ? catalog.categories() : validateCategories(categoryIds);
        String cleanQuery = normalizeQuery(query);
        int capped = Math.max(1, Math.min(setting("materials.refresh.limit.max"), limit));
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
        int minCount = setting("draw.count.min");
        int maxCount = setting("draw.count.max");
        if (request.count() < minCount || request.count() > maxCount) {
            throw new IllegalArgumentException("组合数量必须在 " + minCount + "～" + maxCount + " 之间");
        }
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
            List<MuseMaterial> pool = new ArrayList<>(allMaterials(category.id(), owner));
            pool.sort(Comparator.comparing(MuseMaterial::getId));
            // 预埋机制「缺失回退」：虚构分类池不足时由词库+模板生成补足；真实分类给出可读错误
            generation.ensurePoolCapacity(category, pool, request.count());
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
        Map<String, String> kinds = new LinkedHashMap<>();
        for (MuseCategory category : categories) kinds.put(category.id(), category.contentKind());
        String content = MuseFormatter.render(id, groups, format, json, categoryLabels(categories), kinds);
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
        int capped = Math.max(1, Math.min(setting("history.query.limit.max"), limit));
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
            int noteMax = setting("history.note.max.length");
            String clean = note.trim();
            if (clean.length() > noteMax) throw new IllegalArgumentException("历史备注最多 " + noteMax + " 个字符");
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

    int setting(String key) { return catalog.settingInt(key); }

    private Map<String, String> categoryLabels(List<MuseCategory> categories) {
        Map<String, String> labels = new LinkedHashMap<>();
        for (MuseCategory category : categories) labels.put(category.id(), category.label());
        return labels;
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
        MuseCategory category = catalog.category(input.category());
        int nameMax = setting("material.name.max.length");
        int summaryMin = setting("material.summary.min.length");
        int summaryMax = setting("material.summary.max.length");
        int tagsMax = setting("material.tags.max.count");
        int tagMax = setting("material.tag.max.length");
        String name = input.name() == null ? "" : input.name().trim();
        String summary = input.summary() == null ? "" : input.summary().trim();
        if (name.isEmpty() || name.length() > nameMax) throw new IllegalArgumentException("素材名称必须为 1～" + nameMax + " 个字符");
        if (summary.length() < summaryMin || summary.length() > summaryMax) {
            throw new IllegalArgumentException("素材描述必须为 " + summaryMin + "～" + summaryMax + " 个字符");
        }
        List<String> tags = input.tags() == null ? List.of() : input.tags();
        if (tags.size() > tagsMax) throw new IllegalArgumentException("素材标签最多 " + tagsMax + " 个");
        List<String> cleanTags = new ArrayList<>();
        Set<String> unique = new HashSet<>();
        for (String raw : tags) {
            String tag = raw == null ? "" : raw.trim();
            if (tag.isEmpty() || tag.length() > tagMax || tag.contains(",") || tag.contains("\n") || tag.contains("\r")) {
                throw new IllegalArgumentException("每个标签必须为 1～" + tagMax + " 个字符，且不能包含逗号或换行");
            }
            if (unique.add(tag.toLowerCase(Locale.ROOT))) cleanTags.add(tag);
        }
        MuseMaterial material = new MuseMaterial();
        material.setCategory(category.id());
        material.setName(name);
        material.setSummary(summary);
        material.setTags(String.join(",", cleanTags));
        material.setOwnerUserId(owner);
        material.setAppearance(cleanArchive(input.appearance()));
        material.setPersonality(cleanArchive(input.personality()));
        material.setBackground(cleanArchive(input.background()));
        material.setAbilities(cleanArchive(input.abilities()));
        material.setHabits(cleanArchive(input.habits()));
        material.setRelations(cleanArchive(input.relations()));
        material.setCurrentStatus(cleanArchive(input.currentStatus()));
        return material;
    }

    /** 档案字段单条上限：与素材描述上限一致的宽松约束（500 字符），空值归 null 不落库。 */
    static final int ARCHIVE_FIELD_MAX = 500;
    private static String cleanArchive(String value) {
        if (value == null) return null;
        String clean = value.trim();
        if (clean.isEmpty()) return null;
        if (clean.length() > ARCHIVE_FIELD_MAX) throw new IllegalArgumentException("档案字段最多 " + ARCHIVE_FIELD_MAX + " 个字符");
        return clean;
    }

    private void ensureUniqueName(MuseMaterial candidate, String excludedId, String owner) {
        boolean duplicate = allMaterials(candidate.getCategory(), owner).stream().anyMatch(item ->
                !item.getId().equals(excludedId) && item.getName().equalsIgnoreCase(candidate.getName()));
        if (duplicate) throw new IllegalArgumentException("同一分类已存在同名素材: " + candidate.getName());
    }

    /** 当前用户可见的完整素材池：内置（owner=''）+ 联网缓存（owner=''）+ 自有自定义素材，全部来自数据库。 */
    List<MuseMaterial> allMaterials(String categoryId, String owner) {
        return repository.mapper(MuseMaterialMapper.class).listAccessibleAll(categoryId, owner);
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
        Duration ttl = Duration.ofMinutes(setting("online.cache.ttl.minutes"));
        if (!force && last != null && Duration.between(last, Instant.now()).compareTo(ttl) < 0) {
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
                if (repository.mapper(MuseMaterialMapper.class)
                        .findByCategoryAndName(category.id(), item.getName(), "") == null) {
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
                    updateDigest(digest, item.getAppearance());
                    updateDigest(digest, item.getPersonality());
                    updateDigest(digest, item.getBackground());
                    updateDigest(digest, item.getAbilities());
                    updateDigest(digest, item.getHabits());
                    updateDigest(digest, item.getRelations());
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
    private List<MuseCategory> validateCategories(List<String> ids) {
        int max = setting("draw.categories.max");
        if (ids == null || ids.isEmpty() || ids.size() > max) throw new IllegalArgumentException("请选择 1～" + max + " 个素材分类");
        Set<String> unique = new HashSet<>();
        List<MuseCategory> result = new ArrayList<>();
        for (String id : ids) {
            if (id == null || !unique.add(id)) throw new IllegalArgumentException("分类不能为空或重复");
            result.add(catalog.category(id));
        }
        return result;
    }
    private String normalizeQuery(String query) {
        if (query == null) return "";
        int max = setting("online.query.max.length");
        String clean = query.trim();
        if (clean.length() > max) throw new IllegalArgumentException("联网检索关键词最多 " + max + " 个字符");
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
