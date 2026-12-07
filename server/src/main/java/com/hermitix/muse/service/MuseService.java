package com.hermitix.muse.service;

import com.fasterxml.jackson.core.JsonProcessingException;
import com.fasterxml.jackson.core.type.TypeReference;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.SerializationFeature;
import com.fasterxml.jackson.datatype.jsr310.JavaTimeModule;
import com.hermitix.muse.mapper.MuseDrawMapper;
import com.hermitix.muse.mapper.MuseCategoryFieldMapper;
import com.hermitix.muse.mapper.MuseMaterialMapper;
import com.hermitix.muse.mapper.MuseMaterialTagMapper;
import com.hermitix.muse.mapper.MusePreferenceMapper;
import com.hermitix.muse.mapper.MusePurposeMapper;
import com.hermitix.muse.mapper.MuseProjectMapper;
import com.hermitix.muse.mapper.MuseTagMapper;
import com.hermitix.muse.model.MuseCategory;
import com.hermitix.muse.model.MuseCategoryField;
import com.hermitix.muse.model.MuseDraw;
import com.hermitix.muse.model.MuseDrawGroup;
import com.hermitix.muse.model.MuseDrawRequest;
import com.hermitix.muse.model.MuseDrawResult;
import com.hermitix.muse.model.MuseMaterial;
import com.hermitix.muse.model.MuseMaterialImportItem;
import com.hermitix.muse.model.MuseMaterialInput;
import com.hermitix.muse.model.MuseMaterialPage;
import com.hermitix.muse.model.MuseMaterialQuery;
import com.hermitix.muse.model.MusePreference;
import com.hermitix.muse.model.MusePreferenceInput;
import com.hermitix.muse.model.MusePurpose;
import com.hermitix.muse.model.MusePurposeInput;
import com.hermitix.muse.model.MuseProject;
import com.hermitix.muse.model.MuseProjectInput;
import com.hermitix.muse.model.MuseTag;

import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.security.SecureRandom;
import java.sql.SQLException;
import java.time.Duration;
import java.time.Instant;
import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.HashMap;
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
    /** 加权抽样算法标识（V9 偏好权重路径；均匀路径仍用 java-random-v1 保证零退化）。 */
    public static final String DRAW_ALGORITHM_WEIGHTED = "java-random-w1";
    /** 全局偏好哨兵：purpose_id='*' 的偏好对本次抽卡生效，无论走目的通道还是 legacy 通道。 */
    static final String GLOBAL_PURPOSE = "*";
    private final MuseRepository repository;
    private final MuseRuntimeCatalog catalog;
    private final MuseOnlineProvider online;
    private final MuseGenerationService generation;
    private final RandomGenerator entropy;
    private final ObjectMapper json;
    private final ExecutorService executor;
    private final MuseTagAdmin tagAdmin;
    private final MuseProjectGuard projectGuard;
    private final MusePreferenceAdmin preferenceAdmin;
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
        this.generation = new MuseGenerationService(repository,
                material -> syncMaterialTags(material.getId(), material.getTags()));
        this.executor = Executors.newVirtualThreadPerTaskExecutor();
        this.tagAdmin = new MuseTagAdmin(repository, catalog);
        this.projectGuard = new MuseProjectGuard(repository);
        this.preferenceAdmin = new MusePreferenceAdmin(repository, catalog, json, projectGuard);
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

    /** 桌面端启动元数据：数据库分类列表 + 全部业务配置（键 → 当前值）+ 分类档案字段定义（V11）。 */
    public Map<String, Object> bootstrap(String userId) {
        normalizeUser(userId);
        Map<String, Object> result = new LinkedHashMap<>();
        result.put("categories", categories(userId));
        result.put("settings", catalog.settings());
        List<Map<String, Object>> fields = new ArrayList<>();
        for (MuseCategoryField field : repository.mapper(MuseCategoryFieldMapper.class).listAll()) {
            Map<String, Object> item = new LinkedHashMap<>();
            item.put("categoryId", field.getCategoryId());
            item.put("fieldKey", field.getFieldKey());
            item.put("label", field.getLabel());
            item.put("fieldType", field.getFieldType());
            item.put("sortOrder", field.getSortOrder());
            item.put("required", field.isRequired());
            fields.add(item);
        }
        result.put("categoryFields", fields);
        // 标签维度字典（V13）：维度名 → ACTIVE 标签数；标签筛选与桌面分组提示的字典来源。
        Map<String, Object> tagDimensions = new LinkedHashMap<>();
        for (MuseTagMapper.DimensionCount row : repository.mapper(MuseTagMapper.class).countDimensions()) {
            tagDimensions.put(row.getDimension(), row.getTags());
        }
        result.put("tagDimensions", tagDimensions);
        return result;
    }

    /**
     * 词条管理分页查询（V12）：分类/关键词/状态筛选 + 排序 + 分页。
     * 关键词匹配名称/描述/标签（字面包含，LIKE 转义模式），排序与分页参数白名单校验后落 SQL。
     */
    public MuseMaterialPage materialsPage(MuseMaterialQuery query, String userId) {
        String owner = normalizeUser(userId);
        if (query == null) throw new IllegalArgumentException("分页查询参数不能为空");
        int sizeDefault = setting("materials.page.size.default");
        int sizeMax = setting("materials.page.size.max");
        int page = Math.max(1, query.page());
        int size = Math.max(1, Math.min(sizeMax, query.size() <= 0 ? sizeDefault : query.size()));
        String sort = validatedSort(query.sort());
        String status = query.status() == null || query.status().isBlank() ? null : validatedStatus(query.status());
        String category = query.category() == null || query.category().isBlank()
                ? null : catalog.category(query.category()).id();
        String pattern = likePattern(query.keyword());
        MuseMaterialMapper mapper = repository.mapper(MuseMaterialMapper.class);
        long total = mapper.countPageAccessible(owner, category, pattern, status);
        List<MuseMaterial> items = mapper.pageAccessible(owner, category, pattern, status, sort,
                size, (long) (page - 1) * size);
        return new MuseMaterialPage(items, total, page, size);
    }

    /** 排序白名单：recent=创建时间倒序（默认，与历史列表一致）；name=名称升序。 */
    private static String validatedSort(String sort) {
        if (sort == null || sort.isBlank() || "recent".equals(sort)) return "recent";
        if ("name".equals(sort)) return "name";
        throw new IllegalArgumentException("词条排序仅支持 recent 或 name");
    }

    /** 状态筛选白名单（V12）。 */
    private static String validatedStatus(String status) {
        if ("ENABLED".equals(status) || "DISABLED".equals(status)) return status;
        throw new IllegalArgumentException("词条状态筛选仅支持 ENABLED 或 DISABLED");
    }

    /** 关键词 LIKE 模式：trim + 小写 + 通配符转义（|→||、%→|%、_→|_，ESCAPE '|'），保持字面包含语义。 */
    private static String likePattern(String keyword) {
        if (keyword == null || keyword.isBlank()) return null;
        String needle = keyword.trim().toLowerCase(Locale.ROOT)
                .replace("|", "||").replace("%", "|%").replace("_", "|_");
        return "%" + needle + "%";
    }

    /**
     * 词条状态切换（V12）：对所有可见来源开放（内置 owner='' 或自有自定义）；
     * 停用即退出抽卡池（装载过滤），内容编辑/删除权限不变。同态切换直接返回不写库。
     */
    public MuseMaterial setMaterialStatus(String id, boolean enabled, String userId) {
        String owner = normalizeUser(userId);
        if (id == null || id.isBlank()) throw new IllegalArgumentException("素材 ID 不能为空");
        MuseMaterial material = repository.mapper(MuseMaterialMapper.class).findById(id);
        if (material == null || ("custom".equals(material.getSource())
                && !ownerUser(material.getOwnerUserId()).equals(ownerUser(owner)))) {
            throw new IllegalArgumentException("词条不存在或无权切换状态: " + id);
        }
        String status = enabled ? "ENABLED" : "DISABLED";
        if (status.equals(material.getStatus())) return material;
        LocalDateTime now = LocalDateTime.now();
        int affected = repository.mapper(MuseMaterialMapper.class).updateStatus(id, owner, status, now);
        if (affected != 1) throw new IllegalArgumentException("词条不存在或无权切换状态: " + id);
        material.setStatus(status);
        material.setUpdatedAt(now);
        return material;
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
        syncMaterialTags(material.getId(), material.getTags());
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
        syncMaterialTags(updated.getId(), updated.getTags());
        return updated;
    }

    public void deleteMaterial(String id, String userId) {
        String owner = normalizeUser(userId);
        requireCustomMaterial(id, owner);
        if (repository.mapper(MuseMaterialMapper.class).deleteCustom(id, owner) != 1) {
            throw new IllegalArgumentException("自定义素材不存在或无权删除: " + id);
        }
    }

    // ---- 词条批量导入导出（V14）----

    /**
     * 批量导入自定义素材（V14）：逐条复用单条录入校验链（validatedMaterial），单条业务失败容错——
     * 记录 index/name/reason 后继续后续条目，不冒泡。同名跳过语义与 ensureUniqueName 一致
     * （同分类、忽略大小写、查重域 = 内置 + 联网缓存 + 自有自定义），批内重复一并跳过；
     * 前置查重与写入之间的竞态窗口由唯一键兜底转 skipped。非业务失败（基础设施故障）直接冒泡。
     * 上限来自 muse_setting 的 material.import.batch.max，改库即时生效。
     */
    public Map<String, Object> importMaterials(List<MuseMaterialImportItem> items, String userId) {
        String owner = normalizeUser(userId);
        if (items == null || items.isEmpty()) throw new IllegalArgumentException("导入列表不能为空");
        int max = setting("material.import.batch.max");
        if (items.size() > max) throw new IllegalArgumentException("单次最多导入 " + max + " 条词条");
        MuseMaterialMapper mapper = repository.mapper(MuseMaterialMapper.class);
        Map<String, Set<String>> existingNames = new HashMap<>();
        int imported = 0;
        int skipped = 0;
        int failed = 0;
        List<Map<String, Object>> errors = new ArrayList<>();
        for (int index = 0; index < items.size(); index++) {
            MuseMaterialImportItem item = items.get(index);
            String name = item == null || item.name() == null ? "" : item.name().trim();
            try {
                if (item == null) throw new IllegalArgumentException("词条不能为空");
                String status = validatedImportStatus(item.status());
                MuseMaterial material = validatedMaterial(item.toInput(), owner);
                Set<String> names = existingNames.computeIfAbsent(material.getCategory(),
                        key -> ownerCategoryNames(key, owner));
                if (!names.add(material.getName().toLowerCase(Locale.ROOT))) {
                    skipped++;
                    continue;
                }
                material.setId(UUID.randomUUID().toString());
                material.setSource("custom");
                material.setStatus(status);
                material.setCreatedAt(LocalDateTime.now());
                material.setUpdatedAt(material.getCreatedAt());
                try {
                    mapper.insert(material);
                } catch (RuntimeException failure) {
                    if (isDuplicateKey(failure)) { skipped++; continue; }
                    throw failure;
                }
                syncMaterialTags(material.getId(), material.getTags());
                imported++;
            } catch (IllegalArgumentException failure) {
                failed++;
                errors.add(importError(index, name, failure.getMessage()));
            }
        }
        Map<String, Object> result = new LinkedHashMap<>();
        result.put("total", items.size());
        result.put("imported", imported);
        result.put("skipped", skipped);
        result.put("failed", failed);
        result.put("errors", errors);
        return result;
    }

    /**
     * 导出（V14）：仅当前用户的自定义素材（source=custom，含停用）；category 可空=全部分类。
     * 内置种子与联网缓存不属用户创作数据，不进入导出。item 含 id 便于审计与按 id 清理，
     * 业务字段与导入条目对齐，导出文件可直接回灌（同名跳过 → 幂等）。
     */
    public Map<String, Object> exportMaterials(String category, String userId) {
        String owner = normalizeUser(userId);
        String normalized = category == null || category.isBlank() ? null : catalog.category(category).id();
        List<Map<String, Object>> items = new ArrayList<>();
        for (MuseMaterial material : repository.mapper(MuseMaterialMapper.class).listCustomByOwner(owner, normalized)) {
            Map<String, Object> item = new LinkedHashMap<>();
            item.put("id", material.getId());
            item.put("category", material.getCategory());
            item.put("name", material.getName());
            item.put("summary", material.getSummary());
            item.put("tags", material.getTagList());
            item.put("status", material.getStatus());
            item.put("appearance", material.getAppearance());
            item.put("personality", material.getPersonality());
            item.put("background", material.getBackground());
            item.put("abilities", material.getAbilities());
            item.put("habits", material.getHabits());
            item.put("relations", material.getRelations());
            item.put("currentStatus", material.getCurrentStatus());
            items.add(item);
        }
        Map<String, Object> result = new LinkedHashMap<>();
        result.put("kind", "hermitix-muse-materials");
        result.put("version", 1);
        result.put("exportedAt", LocalDateTime.now());
        result.put("category", normalized);
        result.put("count", items.size());
        result.put("items", items);
        return result;
    }

    /** 导入条目状态白名单：缺省/空/ENABLED=启用；DISABLED=停用；其余值单条失败。 */
    private static String validatedImportStatus(String status) {
        if (status == null || status.isBlank() || "ENABLED".equals(status)) return "ENABLED";
        if ("DISABLED".equals(status)) return "DISABLED";
        throw new IllegalArgumentException("词条状态仅支持 ENABLED 或 DISABLED");
    }

    /** 既有名称集合（忽略大小写）：与 ensureUniqueName 同源（listAccessibleAll 可见池，含停用）。 */
    private Set<String> ownerCategoryNames(String category, String owner) {
        Set<String> names = new HashSet<>();
        for (MuseMaterial item : repository.mapper(MuseMaterialMapper.class).listAccessibleAll(category, owner)) {
            names.add(item.getName().toLowerCase(Locale.ROOT));
        }
        return names;
    }

    private static Map<String, Object> importError(int index, String name, String reason) {
        Map<String, Object> error = new LinkedHashMap<>();
        error.put("index", index);
        error.put("name", name);
        error.put("reason", reason == null ? "导入失败" : reason);
        return error;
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
            requireAccessibleMaterial(id, owner);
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

    // ---- 抽卡偏好（V9）：池修饰规则即数据行，白名单/排除/权重，不改变每轮每类各抽一张的基本规则 ----
    // ---- 标签管理（V11）委托 MuseTagAdmin（2026-12-07 拆出，规则 22）；HTTP 面 API 不变 ----

    public List<MuseTag> tags(String userId) { return tagAdmin.tags(userId); }

    public MuseTag createTag(String name, String userId) { return tagAdmin.createTag(name, userId); }

    public MuseTag renameTag(String id, String name, String userId) { return tagAdmin.renameTag(id, name, userId); }

    public MuseTag mergeTag(String sourceId, String targetId, String userId) { return tagAdmin.mergeTag(sourceId, targetId, userId); }

    public MuseTag disableTag(String id, String userId) { return tagAdmin.disableTag(id, userId); }

    public MuseTag restoreTag(String id, String userId) { return tagAdmin.restoreTag(id, userId); }

    List<Set<String>> resolveTagFilterGroups(List<String> names) { return tagAdmin.resolveTagFilterGroups(names); }

    void applyTagFilter(List<MuseMaterial> pool, List<Set<String>> tagFilterGroups, MuseCategory category) {
        tagAdmin.applyTagFilter(pool, tagFilterGroups, category);
    }

    void syncMaterialTags(String materialId, String tagsCsv) { tagAdmin.syncMaterialTags(materialId, tagsCsv); }

    String ensureTagRowId(String name) { return tagAdmin.ensureTagRowId(name); }

    // ---- 抽卡偏好（V9）委托 MusePreferenceAdmin（2026-12-07 拆出，规则 22）；HTTP 面 API 不变 ----

    public List<Map<String, Object>> preferences(String userId) { return preferenceAdmin.preferences(userId); }

    public List<Map<String, Object>> preferences(String userId, String purposeId) { return preferenceAdmin.preferences(userId, purposeId); }

    public Map<String, Object> createPreference(MusePreferenceInput input, String userId) { return preferenceAdmin.createPreference(input, userId); }

    public Map<String, Object> updatePreference(String id, MusePreferenceInput input, String userId) { return preferenceAdmin.updatePreference(id, input, userId); }

    public void deletePreference(String id, String userId) { preferenceAdmin.deletePreference(id, userId); }

    List<MusePreferenceResolver.Loaded> loadPreferences(String owner, String purposeId, List<String> preferenceIds, List<String> warnings) { return preferenceAdmin.loadPreferences(owner, purposeId, preferenceIds, warnings); }

    static Map<String, Object> appliedMap(MusePreferenceResolver.Applied applied) { return MusePreferenceAdmin.appliedMap(applied); }

    static List<MusePreferenceResolver.Loaded> chainFor(List<MusePreferenceResolver.Loaded> prefs, String categoryId) { return MusePreferenceAdmin.chainFor(prefs, categoryId); }


    private <T> T readJson(String value, Class<T> type) {
        try { return json.readValue(value, type); }
        catch (Exception failure) { throw new IllegalStateException("偏好配置解析失败", failure); }
    }

    private void requireAccessibleMaterial(String id, String owner) {
        MuseMaterial material = repository.mapper(MuseMaterialMapper.class).findById(id);
        if (material == null || ("custom".equals(material.getSource())
                && !ownerUser(material.getOwnerUserId()).equals(ownerUser(owner)))) {
            throw new IllegalArgumentException("词条不存在或无权访问: " + id);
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
        String purposeId = request.purposeId() == null || request.purposeId().isBlank()
                ? null : request.purposeId().trim();
        boolean directCategories = request.categories() != null && !request.categories().isEmpty();
        boolean tagFiltered = request.tags() != null && !request.tags().isEmpty();
        boolean prefSpecified = request.preferenceIds() != null && !request.preferenceIds().isEmpty();
        if (purposeId != null && directCategories) {
            throw new IllegalArgumentException("抽卡目的与分类选择不能同时使用：请二选一");
        }
        if (purposeId != null && tagFiltered) {
            throw new IllegalArgumentException("标签筛选与抽卡目的不能同时使用：目的词条组合已定池");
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
            // 停用词条不参与抽卡（V12）：目的词条组合同样过滤 DISABLED，与 legacy 装载语义一致。
            List<MuseMaterial> liveTerms = terms.stream()
                    .filter(term -> !"DISABLED".equals(term.getStatus())).toList();
            if (liveTerms.isEmpty()) {
                throw new IllegalArgumentException("抽卡目的「" + purpose.getName() + "」的词条均已停用，无法抽卡");
            }
            Set<String> seen = new HashSet<>();
            for (MuseMaterial term : liveTerms) {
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
        // 标签筛选解析（V11）：装载不消耗随机数，复现语义不受影响；空集合 = 不筛选。
        List<Set<String>> tagFilterGroups = resolveTagFilterGroups(request.tags());
        // 偏好装载（V9）：null = 全部启用偏好；空列表 = 显式不带；非空 = 收窄。装载不消耗随机数，复现语义不受影响。
        List<MusePreferenceResolver.Loaded> loadedPrefs = loadPreferences(owner, purposeId, request.preferenceIds(), warnings);
        Map<String, List<MuseMaterial>> pools = new LinkedHashMap<>();
        Map<String, List<MuseMaterial>> selected = new LinkedHashMap<>();
        List<Map<String, Object>> appliedPreferences = new ArrayList<>();
        boolean anyWeighted = false;
        double weightMin = setting("preference.weight.min") / 1000.0;
        double weightMax = setting("preference.weight.max") / 1000.0;
        boolean warnOnFallback = setting("preference.fallback.warn") == 1;
        for (MuseCategory category : categories) {
            List<MuseMaterial> pool = purposePool.containsKey(category.id())
                    ? new ArrayList<>(purposePool.get(category.id()))
                    : new ArrayList<>(enabledMaterials(category.id(), owner));
            // 标签筛选（V11）：仅 legacy 通道（目的词条组合已定池且与标签互斥）。
            if (purposePool.isEmpty() && !tagFilterGroups.isEmpty()) {
                applyTagFilter(pool, tagFilterGroups, category);
            }
            pool.sort(Comparator.comparing(MuseMaterial::getId));
            List<MusePreferenceResolver.Loaded> chain = chainFor(loadedPrefs, category.id());
            List<MuseMaterial> effective = pool;
            boolean weighted = false;
            double[] weights = null;
            if (!chain.isEmpty()) {
                // 偏好链生效：白名单定 membership →（无白名单时）生成回退 → 排除 → 权重。
                MusePreferenceResolver.Outcome outcome = MusePreferenceResolver.resolve(category.id(), pool, chain,
                        request.count(), weightMin, weightMax, warnOnFallback,
                        purpose == null ? (categoryId, candidate, required) ->
                                generation.ensurePoolCapacity(category, candidate, required) : null);
                warnings.addAll(outcome.warnings());
                for (MusePreferenceResolver.Applied applied : outcome.applied()) {
                    appliedPreferences.add(appliedMap(applied));
                }
                effective = new ArrayList<>(outcome.pool());
                weighted = outcome.weighted();
                weights = outcome.weights();
            } else if (purpose == null) {
                // 零偏好 legacy 路径：与既有行为逐字节一致（含生成回退）。
                generation.ensurePoolCapacity(category, pool, request.count());
            }
            // 目的通道已显式选定词条，不再触发生成回退（生成的词条不属于该目的）。
            if (effective.size() < request.count()) {
                throw new IllegalArgumentException("分类「" + category.label() + "」当前只有 " + effective.size()
                        + " 个候选词条，无法无重复抽取 " + request.count() + " 轮；请减少数量或更换词条组合");
            }
            pools.put(category.id(), List.copyOf(effective));
            if (weighted) {
                anyWeighted = true;
                selected.put(category.id(), weightedSample(effective, weights, request.count(), random));
            } else {
                selected.put(category.id(), uniformTake(category, effective, random, request.count()));
            }
        }
        // 指纹：均匀路径保持原输入零退化；加权路径并入生效偏好摘要（算法标识同步区分版本）。
        String fingerprint = anyWeighted
                ? preferenceAwareFingerprint(categories, pools, appliedPreferences)
                : catalogFingerprint(categories, pools);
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
        history.setAlgorithm(anyWeighted ? DRAW_ALGORITHM_WEIGHTED : DRAW_ALGORITHM);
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
        if (!appliedPreferences.isEmpty()) {
            Map<String, Object> prefSnapshot = new LinkedHashMap<>();
            prefSnapshot.put("preferences", appliedPreferences);
            history.setPrefSnapshotJson(writeJson(prefSnapshot));
        }
        history.setCreatedAt(createdAt);
        repository.mapper(MuseDrawMapper.class).insert(history);
        return new MuseDrawResult(id, groups, format, content, List.copyOf(warnings), createdAt, seed,
                false, null, history.getAlgorithm(), fingerprint, purposeId,
                history.getPurposeSnapshotJson() == null ? null : readJson(history.getPurposeSnapshotJson()),
                history.getPrefSnapshotJson() == null ? null : readJson(history.getPrefSnapshotJson()),
                List.copyOf(appliedPreferences));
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
        item.put("prefSnapshot", draw.getPrefSnapshotJson() == null ? null : readJson(draw.getPrefSnapshotJson()));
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

    /** 当前用户可见的完整素材池：内置（owner=''）+ 联网缓存（owner=''）+ 自有自定义素材，全部来自数据库（含停用，供查重与管理视图）。 */
    List<MuseMaterial> allMaterials(String categoryId, String owner) {
        return repository.mapper(MuseMaterialMapper.class).listAccessibleAll(categoryId, owner);
    }

    /** 抽卡装载池：与全量池同可见域，但过滤 status='DISABLED'（V12 停用词条不参与抽卡）。 */
    List<MuseMaterial> enabledMaterials(String categoryId, String owner) {
        return repository.mapper(MuseMaterialMapper.class).listAccessibleEnabled(categoryId, owner);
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
                    syncMaterialTags(item.getId(), item.getTags());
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

    /** 目录指纹（CLI S3 oracle 与服务端共用同一公式，包私有可见供测试夹具调用）。 */
    static String catalogFingerprint(List<MuseCategory> categories, Map<String, List<MuseMaterial>> pools) {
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
    static void updateDigest(MessageDigest digest, String value) {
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

    /**
     * java-random-v1 均匀路径单类选区（CLI S3 离线移植 oracle 与服务端共用同一实现）：
     * 池须已按 ID 排序；消费共享随机流；降序 Fisher-Yates 后取前 count。
     * 池不足时抛与服务端 draw() 相同文案的 IllegalArgumentException。
     */
    static List<MuseMaterial> uniformTake(MuseCategory category, List<MuseMaterial> sortedPool,
                                          RandomGenerator random, int count) {
        if (sortedPool.size() < count) {
            throw new IllegalArgumentException("分类「" + category.label() + "」当前只有 " + sortedPool.size()
                    + " 个候选词条，无法无重复抽取 " + count + " 轮；请减少数量或更换词条组合");
        }
        List<MuseMaterial> shuffled = new ArrayList<>(sortedPool);
        shuffle(shuffled, random);
        return new ArrayList<>(shuffled.subList(0, count));
    }

    /** 指数键无放回加权抽样：k(e) = -ln(u)/w(e)，k 升序取前 count；并列按词条 ID 字典序，保证同种子可复现。
     * 包私有可见：在线 draw 路径与 CLI S4 oracle 夹具共用同一实现。 */
    static List<MuseMaterial> weightedSample(List<MuseMaterial> pool, double[] weights, int count,
                                                     RandomGenerator random) {
        record Keyed(int index, double key, String id) { }
        List<Keyed> keyed = new ArrayList<>(pool.size());
        for (int index = 0; index < pool.size(); index++) {
            double u = random.nextDouble();
            if (u <= 0.0d) u = Double.MIN_VALUE; // nextDouble ∈ [0,1)；防御性避免 -ln(0)
            keyed.add(new Keyed(index, -Math.log(u) / weights[index], pool.get(index).getId()));
        }
        keyed.sort(Comparator.comparingDouble(Keyed::key).thenComparing(Keyed::id));
        List<MuseMaterial> result = new ArrayList<>(count);
        for (int index = 0; index < count; index++) result.add(pool.get(keyed.get(index).index()));
        return result;
    }

    /**
     * 加权路径指纹：在目录指纹输入之外并入生效偏好摘要（模式/命中数/effect），历史复现以快照为准。
     * 包私有静态：在线路径与 CLI S4 oracle 夹具共用（摘要 JSON 由静态 mapper 序列化，
     * 仅含字符串/整数字段，与实例 json 配置等价）。
     */
    static String preferenceAwareFingerprint(List<MuseCategory> categories, Map<String, List<MuseMaterial>> pools,
                                              List<Map<String, Object>> applied) {
        try {
            MessageDigest digest = MessageDigest.getInstance("SHA-256");
            digest.update(catalogFingerprint(categories, pools).getBytes(StandardCharsets.UTF_8));
            digest.update((byte) 31);
            digest.update(APPLIED_JSON.writeValueAsString(applied).getBytes(StandardCharsets.UTF_8));
            return HexFormat.of().formatHex(digest.digest());
        } catch (java.security.NoSuchAlgorithmException impossible) {
            throw new IllegalStateException(impossible);
        } catch (JsonProcessingException failure) {
            throw new IllegalStateException("偏好摘要序列化失败", failure);
        }
    }
    private static final ObjectMapper APPLIED_JSON = new ObjectMapper();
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