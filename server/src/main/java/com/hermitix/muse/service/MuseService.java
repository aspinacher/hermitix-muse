package com.hermitix.muse.service;

import com.fasterxml.jackson.core.type.TypeReference;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.SerializationFeature;
import com.fasterxml.jackson.datatype.jsr310.JavaTimeModule;
import com.hermitix.muse.mapper.MuseDrawMapper;
import com.hermitix.muse.mapper.MuseMaterialMapper;
import com.hermitix.muse.mapper.MusePurposeMapper;
import com.hermitix.muse.mapper.MuseProjectMapper;
import com.hermitix.muse.model.MuseCategory;
import com.hermitix.muse.model.MuseDraw;
import com.hermitix.muse.model.MuseDrawGroup;
import com.hermitix.muse.model.MuseDrawRequest;
import com.hermitix.muse.model.MuseDrawResult;
import com.hermitix.muse.model.MuseMaterial;
import com.hermitix.muse.model.MuseMaterialInput;
import com.hermitix.muse.model.MusePurpose;
import com.hermitix.muse.model.MusePurposeInput;
import com.hermitix.muse.model.MuseProject;
import com.hermitix.muse.model.MuseProjectInput;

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
import java.util.LinkedHashSet;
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

    // ---- 项目归属（Project 1:N Purpose，强归属；归档冻结） ----

    public List<Map<String, Object>> projects(String userId) {
        String owner = normalizeUser(userId);
        List<Map<String, Object>> result = new ArrayList<>();
        int limit = setting("project.list.limit.max");
        for (MuseProject project : repository.mapper(MuseProjectMapper.class).listByOwner(owner, limit)) {
            result.add(projectApi(project));
        }
        return result;
    }

    public Map<String, Object> createProject(MuseProjectInput input, String userId) {
        String owner = normalizeUser(userId);
        String name = projectName(input);
        String description = projectDescription(input);
        MuseProjectMapper mapper = repository.mapper(MuseProjectMapper.class);
        if (mapper.findByName(name, owner) != null) {
            throw new IllegalArgumentException("项目名称已存在: " + name);
        }
        MuseProject project = new MuseProject();
        project.setId(UUID.randomUUID().toString());
        project.setOwnerUserId(owner);
        project.setName(name);
        project.setDescription(description);
        project.setStatus(MuseProjectMapper.STATUS_ACTIVE);
        project.setCreatedAt(LocalDateTime.now());
        project.setUpdatedAt(project.getCreatedAt());
        try { mapper.insert(project); }
        catch (RuntimeException failure) {
            if (isDuplicateKey(failure)) throw new IllegalArgumentException("项目名称已存在: " + name);
            throw failure;
        }
        return projectApi(project);
    }

    public Map<String, Object> updateProject(String id, MuseProjectInput input, String userId) {
        String owner = normalizeUser(userId);
        MuseProjectMapper mapper = repository.mapper(MuseProjectMapper.class);
        MuseProject project = requireProject(id, owner);
        requireActiveProject(project, "修改项目");
        String name = projectName(input);
        String description = projectDescription(input);
        MuseProject conflict = mapper.findByName(name, owner);
        if (conflict != null && !conflict.getId().equals(id)) {
            throw new IllegalArgumentException("项目名称已存在: " + name);
        }
        project.setName(name);
        project.setDescription(description);
        project.setUpdatedAt(LocalDateTime.now());
        try {
            if (mapper.update(project) != 1) throw new IllegalArgumentException("项目不存在或无权修改: " + id);
        } catch (RuntimeException failure) {
            if (isDuplicateKey(failure)) throw new IllegalArgumentException("项目名称已存在: " + name);
            throw failure;
        }
        return projectApi(project);
    }

    /** 归档：名下目的冻结（不可改、不可 purposeId 抽卡），历史只读；ARCHIVED 非终态。 */
    public Map<String, Object> archiveProject(String id, String userId) {
        return changeProjectStatus(id, userId, MuseProjectMapper.STATUS_ARCHIVED, "归档");
    }

    /** 恢复：名下目的回到可用状态。 */
    public Map<String, Object> restoreProject(String id, String userId) {
        return changeProjectStatus(id, userId, MuseProjectMapper.STATUS_ACTIVE, "恢复");
    }

    private Map<String, Object> changeProjectStatus(String id, String userId, String status, String action) {
        String owner = normalizeUser(userId);
        MuseProjectMapper mapper = repository.mapper(MuseProjectMapper.class);
        MuseProject project = requireProject(id, owner);
        if (mapper.updateStatus(id, owner, status, LocalDateTime.now()) != 1) {
            throw new IllegalArgumentException("项目不存在或无权" + action + ": " + id);
        }
        project.setStatus(status);
        return projectApi(project);
    }

    private MuseProject requireProject(String id, String owner) {
        if (id == null || id.isBlank()) throw new IllegalArgumentException("项目 ID 不能为空");
        MuseProject project = repository.mapper(MuseProjectMapper.class).findById(id.trim(), owner);
        if (project == null) throw new IllegalArgumentException("项目不存在或无权访问: " + id);
        return project;
    }

    /** 归属校验：项目存在且属于当前用户、状态 ACTIVE（越权按不存在处理，反枚举）。 */
    private MuseProject requireActiveProject(String projectId, String owner) {
        MuseProject project = requireProject(projectId, owner);
        requireActiveProject(project, "创建或修改抽卡目的");
        return project;
    }

    private static void requireActiveProject(MuseProject project, String action) {
        if (!MuseProjectMapper.STATUS_ACTIVE.equals(project.getStatus())) {
            throw new IllegalArgumentException("项目已归档，不可" + action + ": " + project.getName());
        }
    }

    private String projectName(MuseProjectInput input) {
        if (input == null || input.name() == null || input.name().isBlank()) {
            throw new IllegalArgumentException("项目名称不能为空");
        }
        String name = input.name().trim();
        int max = setting("project.name.max.length");
        if (name.length() > max) throw new IllegalArgumentException("项目名称最多 " + max + " 个字符");
        return name;
    }

    private String projectDescription(MuseProjectInput input) {
        if (input == null || input.description() == null || input.description().isBlank()) return null;
        int max = setting("project.description.max.length");
        String clean = input.description().trim();
        if (clean.length() > max) throw new IllegalArgumentException("项目说明最多 " + max + " 个字符");
        return clean;
    }

    private Map<String, Object> projectApi(MuseProject project) {
        Map<String, Object> item = new LinkedHashMap<>();
        item.put("id", project.getId());
        item.put("name", project.getName());
        item.put("description", project.getDescription());
        item.put("status", project.getStatus());
        item.put("purposeCount", countPurposes(project.getId()));
        item.put("createdAt", project.getCreatedAt());
        item.put("updatedAt", project.getUpdatedAt());
        return item;
    }

    private int countPurposes(String projectId) {
        return repository.mapper(MusePurposeMapper.class).countByProject(projectId);
    }

    // ---- 抽卡目的与词条组合配置 ----

    /** 列出当前用户的抽卡目的（含词条 ID 列表），供桌面端动态构建选择器。 */
    public List<Map<String, Object>> purposes(String userId) {
        String owner = normalizeUser(userId);
        List<Map<String, Object>> result = new ArrayList<>();
        int limit = setting("purpose.list.limit.max");
        for (MusePurpose purpose : repository.mapper(MusePurposeMapper.class).listByOwner(owner, limit)) {
            result.add(purposeApi(purpose));
        }
        return result;
    }

    public Map<String, Object> createPurpose(MusePurposeInput input, String userId) {
        String owner = normalizeUser(userId);
        MuseProject project = requireActiveProject(input == null ? null : input.projectId(), owner);
        List<String> terms = validatedTerms(input, owner);
        String name = purposeName(input);
        MusePurposeMapper mapper = repository.mapper(MusePurposeMapper.class);
        if (mapper.findByName(name, project.getId()) != null) {
            throw new IllegalArgumentException("项目「" + project.getName() + "」下已存在同名抽卡目的: " + name);
        }
        MusePurpose purpose = new MusePurpose();
        purpose.setId(UUID.randomUUID().toString());
        purpose.setOwnerUserId(owner);
        purpose.setProjectId(project.getId());
        purpose.setName(name);
        purpose.setDescription(purposeDescription(input));
        purpose.setEnabled(input.enabled() == null || input.enabled());
        purpose.setCreatedAt(LocalDateTime.now());
        purpose.setUpdatedAt(purpose.getCreatedAt());
        try {
            mapper.insert(purpose);
            saveTerms(mapper, purpose.getId(), terms);
        } catch (RuntimeException failure) {
            if (isDuplicateKey(failure)) throw new IllegalArgumentException("项目「" + project.getName() + "」下已存在同名抽卡目的: " + name);
            throw failure;
        }
        return purposeApi(purpose);
    }

    public Map<String, Object> updatePurpose(String id, MusePurposeInput input, String userId) {
        String owner = normalizeUser(userId);
        MusePurposeMapper mapper = repository.mapper(MusePurposeMapper.class);
        MusePurpose existing = requirePurpose(id, owner);
        MuseProject project = requireActiveProject(existing.getProjectId(), owner);
        if (input != null && input.projectId() != null && !input.projectId().isBlank()
                && !project.getId().equals(input.projectId().trim())) {
            throw new IllegalArgumentException("抽卡目的归属项目不可变更");
        }
        List<String> terms = validatedTerms(input, owner);
        String name = purposeName(input);
        MusePurpose conflict = mapper.findByName(name, project.getId());
        if (conflict != null && !conflict.getId().equals(id)) {
            throw new IllegalArgumentException("项目「" + project.getName() + "」下已存在同名抽卡目的: " + name);
        }
        existing.setName(name);
        existing.setDescription(purposeDescription(input));
        existing.setEnabled(input.enabled() == null || input.enabled());
        existing.setUpdatedAt(LocalDateTime.now());
        try {
            if (mapper.update(existing) != 1) throw new IllegalArgumentException("抽卡目的不存在或无权修改: " + id);
            mapper.deleteTerms(id);
            saveTerms(mapper, id, terms);
        } catch (RuntimeException failure) {
            if (isDuplicateKey(failure)) throw new IllegalArgumentException("抽卡目的名称已存在: " + name);
            throw failure;
        }
        return purposeApi(existing);
    }

    public void deletePurpose(String id, String userId) {
        String owner = normalizeUser(userId);
        MusePurpose existing = requirePurpose(id, owner);
        requireActiveProject(existing.getProjectId(), owner);
        MusePurposeMapper mapper = repository.mapper(MusePurposeMapper.class);
        mapper.deleteTerms(id);
        if (mapper.deleteById(id, owner) != 1) {
            throw new IllegalArgumentException("抽卡目的不存在或无权删除: " + id);
        }
    }

    private MusePurpose requirePurpose(String id, String owner) {
        if (id == null || id.isBlank()) throw new IllegalArgumentException("抽卡目的 ID 不能为空");
        MusePurpose purpose = repository.mapper(MusePurposeMapper.class).findById(id.trim(), owner);
        if (purpose == null) throw new IllegalArgumentException("抽卡目的不存在或无权访问: " + id);
        return purpose;
    }

    private String purposeName(MusePurposeInput input) {
        if (input == null || input.name() == null || input.name().isBlank()) {
            throw new IllegalArgumentException("抽卡目的名称不能为空");
        }
        String name = input.name().trim();
        int max = setting("purpose.name.max.length");
        if (name.length() > max) throw new IllegalArgumentException("抽卡目的名称最多 " + max + " 个字符");
        return name;
    }

    private String purposeDescription(MusePurposeInput input) {
        if (input == null || input.description() == null || input.description().isBlank()) return null;
        int max = setting("purpose.description.max.length");
        String clean = input.description().trim();
        if (clean.length() > max) throw new IllegalArgumentException("抽卡目的说明最多 " + max + " 个字符");
        return clean;
    }

    /** 词条组合校验：至少一个、去重、存在且当前用户可访问（内置/缓存全局，自定义按 owner 隔离）。 */
    private List<String> validatedTerms(MusePurposeInput input, String owner) {
        if (input == null || input.materialIds() == null || input.materialIds().isEmpty()) {
            throw new IllegalArgumentException("抽卡目的至少要选择一个词条");
        }
        int max = setting("purpose.terms.max");
        if (input.materialIds().size() > max) throw new IllegalArgumentException("单个抽卡目的最多关联 " + max + " 个词条");
        Set<String> unique = new LinkedHashSet<>();
        for (String id : input.materialIds()) {
            if (id == null || id.isBlank()) throw new IllegalArgumentException("词条 ID 不能为空");
            if (!unique.add(id.trim())) throw new IllegalArgumentException("词条不能重复选择: " + id);
        }
        for (String id : unique) {
            MuseMaterial material = repository.mapper(MuseMaterialMapper.class).findById(id);
            if (material == null || ("custom".equals(material.getSource())
                    && !ownerUser(material.getOwnerUserId()).equals(ownerUser(owner)))) {
                throw new IllegalArgumentException("词条不存在或无权访问: " + id);
            }
        }
        return new ArrayList<>(unique);
    }

    private static String ownerUser(String value) { return value == null || value.isBlank() ? "local" : value.trim(); }

    private void saveTerms(MusePurposeMapper mapper, String purposeId, List<String> terms) {
        for (int index = 0; index < terms.size(); index++) {
            mapper.insertTerm(purposeId, terms.get(index), index);
        }
    }

    private Map<String, Object> purposeApi(MusePurpose purpose) {
        Map<String, Object> item = new LinkedHashMap<>();
        item.put("id", purpose.getId());
        item.put("projectId", purpose.getProjectId());
        item.put("name", purpose.getName());
        item.put("description", purpose.getDescription());
        item.put("enabled", purpose.isEnabled());
        item.put("termIds", repository.mapper(MusePurposeMapper.class).listTermIds(purpose.getId()));
        item.put("createdAt", purpose.getCreatedAt());
        item.put("updatedAt", purpose.getUpdatedAt());
        return item;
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
        String purposeId = request.purposeId() == null || request.purposeId().isBlank()
                ? null : request.purposeId().trim();
        boolean directCategories = request.categories() != null && !request.categories().isEmpty();
        if (purposeId != null && directCategories) {
            throw new IllegalArgumentException("抽卡目的与分类选择不能同时使用：请二选一");
        }
        if (purposeId == null && !directCategories) {
            throw new IllegalArgumentException("请选择抽卡分类或指定抽卡目的");
        }

        // 目的通道：分类与候选池均来自目的的词条组合（顺序即消费顺序）。
        MusePurpose purpose = null;
        Map<String, List<MuseMaterial>> purposePool = new LinkedHashMap<>();
        List<MuseCategory> categories;
        if (purposeId != null) {
            purpose = repository.mapper(MusePurposeMapper.class).findById(purposeId, owner);
            if (purpose == null || !purpose.isEnabled()) {
                throw new IllegalArgumentException("抽卡目的不存在或已停用: " + purposeId);
            }
            // 项目归档 ⇒ 名下目的冻结：不可作为 purposeId 抽卡（历史只读不受影响）。
            requireActiveProject(purpose.getProjectId(), owner);
            List<MuseMaterial> terms = repository.mapper(MusePurposeMapper.class).listTerms(purposeId);
            if (terms.isEmpty()) {
                throw new IllegalArgumentException("抽卡目的「" + purpose.getName() + "」未配置任何词条");
            }
            Set<String> seen = new HashSet<>();
            for (MuseMaterial term : terms) {
                if (!seen.add(term.getId())) {
                    throw new IllegalArgumentException("抽卡目的包含重复词条: " + term.getId());
                }
                purposePool.computeIfAbsent(term.getCategory(), key -> new ArrayList<>()).add(term);
            }
            List<String> categoryIds = new ArrayList<>(purposePool.keySet());
            categories = validateCategories(categoryIds);
        } else {
            categories = validateCategories(request.categories());
        }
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
            List<MuseMaterial> pool = purposePool.containsKey(category.id())
                    ? new ArrayList<>(purposePool.get(category.id()))
                    : new ArrayList<>(allMaterials(category.id(), owner));
            pool.sort(Comparator.comparing(MuseMaterial::getId));
            // 目的通道已显式选定词条，不再触发生成回退（生成的词条不属于该目的）。
            if (purpose == null) generation.ensurePoolCapacity(category, pool, request.count());
            if (pool.size() < request.count()) {
                throw new IllegalArgumentException("分类「" + category.label() + "」当前只有 " + pool.size()
                        + " 个候选词条，无法无重复抽取 " + request.count() + " 轮；请减少数量或更换词条组合");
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
        history.setPurposeId(purposeId);
        if (purpose != null) {
            Map<String, Object> snapshot = new LinkedHashMap<>();
            snapshot.put("id", purpose.getId());
            snapshot.put("projectId", purpose.getProjectId());
            snapshot.put("name", purpose.getName());
            snapshot.put("categories", categories.stream().map(MuseCategory::id).toList());
            snapshot.put("terms", repository.mapper(MusePurposeMapper.class).listTermIds(purposeId));
            history.setPurposeSnapshotJson(writeJson(snapshot));
        }
        history.setCreatedAt(createdAt);
        repository.mapper(MuseDrawMapper.class).insert(history);
        return new MuseDrawResult(id, groups, format, content, List.copyOf(warnings), createdAt, seed,
                false, null, DRAW_ALGORITHM, fingerprint, purposeId, history.getPurposeSnapshotJson());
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
        item.put("purposeId", draw.getPurposeId());
        item.put("purposeSnapshot", draw.getPurposeSnapshotJson() == null ? null : readJson(draw.getPurposeSnapshotJson()));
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
