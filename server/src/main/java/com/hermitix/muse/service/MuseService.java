package com.hermitix.muse.service;

import com.fasterxml.jackson.core.JsonProcessingException;
import com.fasterxml.jackson.core.type.TypeReference;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.SerializationFeature;
import com.fasterxml.jackson.datatype.jsr310.JavaTimeModule;
import com.hermitix.muse.mapper.MuseDrawMapper;
import com.hermitix.muse.mapper.MuseCategoryFieldMapper;
import com.hermitix.muse.mapper.MuseComboMapper;
import com.hermitix.muse.mapper.MuseMaterialMapper;
import com.hermitix.muse.mapper.MuseMaterialTagMapper;
import com.hermitix.muse.mapper.MusePreferenceMapper;
import com.hermitix.muse.mapper.MusePurposeMapper;
import com.hermitix.muse.mapper.MuseProjectMapper;
import com.hermitix.muse.mapper.MuseTagMapper;
import com.hermitix.muse.model.MuseCategory;
import com.hermitix.muse.model.MuseCategoryField;
import com.hermitix.muse.model.MuseCombo;
import com.hermitix.muse.model.MuseComboInput;
import com.hermitix.muse.model.MuseComboSlot;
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
    /** 组合通道算法标识（V13/P2）：槽位子种子派生（sha256 截断）+ 槽内均匀无放回，与 legacy 派生方式不同故单独标识。 */
    public static final String DRAW_ALGORITHM_COMBO = "java-random-c1";
    /** 全局偏好哨兵：purpose_id='*' 的偏好对本次抽卡生效，无论走目的通道还是 legacy 通道。 */
    static final String GLOBAL_PURPOSE = "*";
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
        this.generation = new MuseGenerationService(repository,
                material -> syncMaterialTags(material.getId(), material.getTags()));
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
        // 标签维度字典（V13）：维度名 → ACTIVE 标签数；组合槽位维度约束与桌面分组提示的字典来源。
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

    // ---- 组合模板（V13 / 组合化重设计 P1）：槽位序列即配方；CRUD 先行，组合抽卡通道随 P2 引擎落地 ----

    /** 组合状态口径常量（数据访问层唯一定义）。 */
    public static final String COMBO_ENABLED = "ENABLED";
    public static final String COMBO_DISABLED = "DISABLED";

    /** 列出当前用户组合（含槽位全量），供桌面端与抽卡通道消费。 */
    public List<Map<String, Object>> combos(String userId) {
        String owner = normalizeUser(userId);
        List<Map<String, Object>> result = new ArrayList<>();
        int limit = setting("combo.max.per.owner");
        for (MuseCombo combo : repository.mapper(MuseComboMapper.class).listByOwner(owner, limit)) {
            result.add(comboApi(combo));
        }
        return result;
    }

    /** 单查当前用户组合（含槽位明细）；不存在或无权访问按资源级语义拒绝。 */
    public Map<String, Object> combo(String userId, String id) {
        String owner = normalizeUser(userId);
        return comboApi(requireCombo(id, owner));
    }

    public Map<String, Object> createCombo(MuseComboInput input, String userId) {
        String owner = normalizeUser(userId);
        List<MuseComboSlot> slots = validatedSlots(input, owner);
        String clean = comboName(input);
        MuseComboMapper mapper = repository.mapper(MuseComboMapper.class);
        if (mapper.countByOwner(owner) >= setting("combo.max.per.owner")) {
            throw new IllegalArgumentException("组合数量已达上限 " + setting("combo.max.per.owner"));
        }
        if (mapper.findByName(clean, owner) != null) throw new IllegalArgumentException("已存在同名组合: " + clean);
        MuseCombo combo = new MuseCombo();
        combo.setId(UUID.randomUUID().toString());
        combo.setOwnerUserId(owner);
        combo.setName(clean);
        combo.setDescription(comboDescription(input));
        combo.setStatus(COMBO_ENABLED);
        combo.setCreatedAt(LocalDateTime.now());
        combo.setUpdatedAt(combo.getCreatedAt());
        mapper.insert(combo);
        saveSlots(mapper, combo.getId(), slots);
        return comboApi(mapper.findById(combo.getId(), owner));
    }

    /** PUT 全量更新：名称/说明 + 槽位整体替换（按数组顺序重建 slot_index）；DISABLED 组合禁止修改。 */
    public Map<String, Object> updateCombo(String id, MuseComboInput input, String userId) {
        String owner = normalizeUser(userId);
        MuseCombo existing = requireCombo(id, owner);
        if (COMBO_DISABLED.equals(existing.getStatus())) {
            throw new IllegalArgumentException("组合已停用，请先启用再修改");
        }
        List<MuseComboSlot> slots = validatedSlots(input, owner);
        String clean = comboName(input);
        MuseComboMapper mapper = repository.mapper(MuseComboMapper.class);
        MuseCombo clash = mapper.findByName(clean, owner);
        if (clash != null && !clash.getId().equals(existing.getId())) {
            throw new IllegalArgumentException("已存在同名组合: " + clean);
        }
        existing.setName(clean);
        existing.setDescription(comboDescription(input));
        existing.setUpdatedAt(LocalDateTime.now());
        mapper.update(existing);
        mapper.deleteSlots(existing.getId());
        saveSlots(mapper, existing.getId(), slots);
        return comboApi(mapper.findById(existing.getId(), owner));
    }

    /** 删除：仅自定义组合（内置 owner='' 只读，沿用 builtin 语义）；历史快照不失效。 */
    public Map<String, Object> deleteCombo(String id, String userId) {
        String owner = normalizeUser(userId);
        requireCombo(id, owner);
        if (owner.isEmpty()) throw new IllegalArgumentException("内置组合不可删除");
        MuseComboMapper mapper = repository.mapper(MuseComboMapper.class);
        mapper.deleteSlots(id.trim());
        mapper.deleteById(id.trim(), owner);
        return Map.of("id", id.trim(), "deleted", true);
    }

    /** 停用/启用：DISABLED 组合不可抽卡（P2 引擎落地校验）。 */
    public Map<String, Object> setComboStatus(String id, boolean enable, String userId) {
        String owner = normalizeUser(userId);
        requireCombo(id, owner);
        MuseComboMapper mapper = repository.mapper(MuseComboMapper.class);
        mapper.updateStatus(id.trim(), owner, enable ? COMBO_ENABLED : COMBO_DISABLED, LocalDateTime.now());
        return comboApi(mapper.findById(id.trim(), owner));
    }

    private MuseCombo requireCombo(String id, String owner) {
        if (id == null || id.isBlank()) throw new IllegalArgumentException("组合 ID 不能为空");
        MuseCombo combo = repository.mapper(MuseComboMapper.class).findById(id.trim(), owner);
        if (combo == null) throw new IllegalArgumentException("组合不存在或无权访问: " + id);
        return combo;
    }

    /** 槽位校验（D7）：至少一槽；名称/数量阈值来自 muse_setting；候选来源至少一种非空；词条存在且可访问。 */
    private List<MuseComboSlot> validatedSlots(MuseComboInput input, String owner) {
        if (input == null || input.slots().isEmpty()) throw new IllegalArgumentException("组合至少要有一个槽位");
        int slotsMax = setting("combo.slots.max");
        if (input.slots().size() > slotsMax) throw new IllegalArgumentException("单个组合最多 " + slotsMax + " 个槽位");
        int nameMax = setting("combo.slot.name.max.length");
        int countMax = setting("combo.slot.count.max");
        List<MuseComboSlot> slots = new ArrayList<>();
        Set<String> seenNames = new LinkedHashSet<>();
        int index = 0;
        for (MuseComboInput.ComboSlotSpec spec : input.slots()) {
            if (spec == null) throw new IllegalArgumentException("槽位定义不能为空");
            if (spec.name() == null || spec.name().isBlank()) throw new IllegalArgumentException("槽位名称不能为空");
            String name = spec.name().trim();
            if (name.length() > nameMax) throw new IllegalArgumentException("槽位名称最多 " + nameMax + " 个字符");
            if (!seenNames.add(name)) throw new IllegalArgumentException("槽位名称不能重复: " + name);
            List<String> entryIds = new ArrayList<>();
            if (spec.entryIds() != null) {
                Set<String> unique = new LinkedHashSet<>();
                for (String entryId : spec.entryIds()) {
                    if (entryId == null || entryId.isBlank()) throw new IllegalArgumentException("词条 ID 不能为空");
                    if (!unique.add(entryId.trim())) throw new IllegalArgumentException("词条不能重复选择: " + entryId);
                }
                entryIds.addAll(unique);
            }
            boolean hasEntry = !entryIds.isEmpty();
            boolean hasCategory = spec.categoryId() != null && !spec.categoryId().isBlank();
            boolean hasFilter = spec.tagFilter() != null
                    && ((spec.tagFilter().include() != null && !spec.tagFilter().include().isEmpty())
                        || (spec.tagFilter().exclude() != null && !spec.tagFilter().exclude().isEmpty()));
            if (!hasEntry && !hasCategory && !hasFilter) {
                throw new IllegalArgumentException("槽位「" + name + "」至少需要一种候选来源（词条/分类/维度约束）");
            }
            if (hasCategory) {
                catalog.category(spec.categoryId().trim());
            }
            if (hasFilter) {
                // hasFilter 只要求单侧非空：未传侧为 null，遍历前必须防护
                //（客户端仅传 include 不传 exclude 键时，原实现对 null 侧直接 for-each → NPE → 500）。
                if (spec.tagFilter().include() != null) {
                    for (String tagId : spec.tagFilter().include()) requireTag(tagId);
                }
                if (spec.tagFilter().exclude() != null) {
                    for (String tagId : spec.tagFilter().exclude()) requireTag(tagId);
                }
            }
            if (hasEntry) {
                for (String entryId : entryIds) requireAccessibleMaterial(entryId, owner);
            }
            int count = spec.count() == null ? 1 : spec.count();
            if (count < 1 || count > countMax) {
                throw new IllegalArgumentException("槽位「" + name + "」每槽张数须在 1~" + countMax + " 之间");
            }
            MuseComboSlot slot = new MuseComboSlot();
            slot.setSlotIndex(index++);
            slot.setName(name);
            slot.setCategoryId(hasCategory ? spec.categoryId().trim() : null);
            slot.setTagFilterJson(hasFilter ? tagFilterJson(spec.tagFilter()) : null);
            slot.setEntryIdsJson(hasEntry ? entryIdsJson(entryIds) : null);
            slot.setCount(count);
            slots.add(slot);
        }
        return slots;
    }

    /** tagFilter 序列化：与偏好 tagRule 同构 {"include":[], "exclude":[]}；空侧省略。 */
    private String tagFilterJson(MuseComboInput.TagFilter filter) {
        Map<String, List<String>> payload = new LinkedHashMap<>();
        if (filter.include() != null && !filter.include().isEmpty()) payload.put("include", filter.include());
        if (filter.exclude() != null && !filter.exclude().isEmpty()) payload.put("exclude", filter.exclude());
        try {
            return new com.fasterxml.jackson.databind.ObjectMapper().writeValueAsString(payload);
        } catch (com.fasterxml.jackson.core.JacksonException error) {
            throw new IllegalArgumentException("维度约束序列化失败");
        }
    }

    private String entryIdsJson(List<String> entryIds) {
        try {
            return new com.fasterxml.jackson.databind.ObjectMapper().writeValueAsString(entryIds);
        } catch (com.fasterxml.jackson.core.JacksonException error) {
            throw new IllegalArgumentException("槽位词条清单序列化失败");
        }
    }

    private void saveSlots(MuseComboMapper mapper, String comboId, List<MuseComboSlot> slots) {
        for (MuseComboSlot slot : slots) {
            slot.setComboId(comboId);
            mapper.insertSlot(slot);
        }
    }

    private String comboName(MuseComboInput input) {
        if (input == null || input.name() == null || input.name().isBlank()) {
            throw new IllegalArgumentException("组合名称不能为空");
        }
        String clean = input.name().trim();
        int max = setting("combo.name.max.length");
        if (clean.length() > max) throw new IllegalArgumentException("组合名称最多 " + max + " 个字符");
        return clean;
    }

    private String comboDescription(MuseComboInput input) {
        if (input == null || input.description() == null || input.description().isBlank()) return null;
        int max = setting("project.description.max.length");
        String clean = input.description().trim();
        if (clean.length() > max) throw new IllegalArgumentException("组合说明最多 " + max + " 个字符");
        return clean;
    }

    private Map<String, Object> comboApi(MuseCombo combo) {
        Map<String, Object> item = new LinkedHashMap<>();
        item.put("id", combo.getId());
        item.put("name", combo.getName());
        item.put("description", combo.getDescription());
        item.put("status", combo.getStatus());
        List<Map<String, Object>> slotItems = new ArrayList<>();
        for (MuseComboSlot slot : repository.mapper(MuseComboMapper.class).listSlots(combo.getId())) {
            Map<String, Object> slotItem = new LinkedHashMap<>();
            slotItem.put("slotIndex", slot.getSlotIndex());
            slotItem.put("name", slot.getName());
            slotItem.put("categoryId", slot.getCategoryId());
            if (slot.getTagFilterJson() != null) {
                try {
                    slotItem.put("tagFilter", new com.fasterxml.jackson.databind.ObjectMapper()
                            .readValue(slot.getTagFilterJson(), new com.fasterxml.jackson.core.type.TypeReference<Map<String, List<String>>>() { }));
                } catch (com.fasterxml.jackson.core.JacksonException error) {
                    slotItem.put("tagFilter", Map.of());
                }
            }
            if (slot.getEntryIdsJson() != null) {
                try {
                    slotItem.put("entryIds", new com.fasterxml.jackson.databind.ObjectMapper()
                            .readValue(slot.getEntryIdsJson(), new com.fasterxml.jackson.core.type.TypeReference<List<String>>() { }));
                } catch (com.fasterxml.jackson.core.JacksonException error) {
                    slotItem.put("entryIds", List.of());
                }
            }
            slotItem.put("count", slot.getCount());
            slotItems.add(slotItem);
        }
        item.put("slots", slotItems);
        item.put("createdAt", combo.getCreatedAt());
        item.put("updatedAt", combo.getUpdatedAt());
        return item;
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

    public List<Map<String, Object>> preferences(String userId) { return preferences(userId, null); }

    /** 列出当前用户偏好；purposeId 过滤可选（'*' 单列全局桶）。 */
    public List<Map<String, Object>> preferences(String userId, String purposeId) {
        String owner = normalizeUser(userId);
        String filter = purposeId == null || purposeId.isBlank() ? null : purposeId.trim();
        List<Map<String, Object>> result = new ArrayList<>();
        int limit = setting("preference.list.limit.max");
        for (MusePreference preference : repository.mapper(MusePreferenceMapper.class).listByOwner(owner, filter, limit)) {
            result.add(preferenceApi(preference));
        }
        return result;
    }

    public Map<String, Object> createPreference(MusePreferenceInput input, String userId) {
        String owner = normalizeUser(userId);
        MusePreference preference = validatedPreference(input, owner);
        preference.setId(UUID.randomUUID().toString());
        preference.setOwnerUserId(owner);
        preference.setCreatedAt(LocalDateTime.now());
        preference.setUpdatedAt(preference.getCreatedAt());
        MusePreferenceMapper mapper = repository.mapper(MusePreferenceMapper.class);
        int maxPerPurpose = setting("preference.max.per.purpose");
        if (mapper.countByPurpose(owner, preference.getPurposeId()) >= maxPerPurpose) {
            throw new IllegalArgumentException("该目的下偏好数量已达上限 " + maxPerPurpose + " 条");
        }
        requireUniquePreferenceName(preference, null, mapper);
        try {
            mapper.insert(preference);
        } catch (RuntimeException failure) {
            if (isDuplicateKey(failure)) throw new IllegalArgumentException("同一目的与范围内已存在同名偏好: " + preference.getName());
            throw failure;
        }
        return preferenceApi(preference);
    }

    public Map<String, Object> updatePreference(String id, MusePreferenceInput input, String userId) {
        String owner = normalizeUser(userId);
        MusePreferenceMapper mapper = repository.mapper(MusePreferenceMapper.class);
        MusePreference existing = requirePreference(id, owner);
        requirePreferenceEditable(existing, "修改");
        if (input == null || input.purposeId() == null || !input.purposeId().trim().equals(existing.getPurposeId())) {
            throw new IllegalArgumentException("偏好所属抽卡目的不可变更");
        }
        MusePreference updated = validatedPreference(input, owner);
        updated.setId(existing.getId());
        updated.setOwnerUserId(owner);
        updated.setPurposeId(existing.getPurposeId());
        updated.setCreatedAt(existing.getCreatedAt());
        updated.setUpdatedAt(LocalDateTime.now());
        requireUniquePreferenceName(updated, existing.getId(), mapper);
        if (mapper.update(updated) != 1) throw new IllegalArgumentException("偏好不存在或无权修改: " + id);
        return preferenceApi(updated);
    }

    public void deletePreference(String id, String userId) {
        String owner = normalizeUser(userId);
        MusePreference existing = requirePreference(id, owner);
        requirePreferenceEditable(existing, "删除");
        if (repository.mapper(MusePreferenceMapper.class).deleteById(id, owner) != 1) {
            throw new IllegalArgumentException("偏好不存在或无权删除: " + id);
        }
    }

    private MusePreference requirePreference(String id, String owner) {
        if (id == null || id.isBlank()) throw new IllegalArgumentException("偏好 ID 不能为空");
        MusePreference preference = repository.mapper(MusePreferenceMapper.class).findById(id.trim(), owner);
        if (preference == null) throw new IllegalArgumentException("偏好不存在或无权访问: " + id);
        return preference;
    }

    /** 偏好编辑冻结：挂在项目目的下的偏好随目的冻结（归档项目不可建/改/删）；全局偏好不受项目状态约束。 */
    private void requirePreferenceEditable(MusePreference preference, String action) {
        if (GLOBAL_PURPOSE.equals(preference.getPurposeId())) return;
        MusePurpose purpose = requirePurpose(preference.getPurposeId(), preference.getOwnerUserId());
        requireActiveProject(requireProject(purpose.getProjectId(), preference.getOwnerUserId()), action + "偏好");
    }

    /** 同一 owner + 目的 + 范围（scope+category）内偏好名称唯一；排除自身后仍冲突即拒绝。 */
    private void requireUniquePreferenceName(MusePreference candidate, String excludedId, MusePreferenceMapper mapper) {
        MusePreference conflict = mapper.findByName(candidate.getOwnerUserId(), candidate.getPurposeId(),
                candidate.getScope(), candidate.getCategory(), candidate.getName());
        if (conflict != null && !conflict.getId().equals(excludedId)) {
            throw new IllegalArgumentException("同一目的与范围内已存在同名偏好: " + candidate.getName());
        }
    }

    // ---- 标签管理（V11）：结构化标签列表/创建/改名/合并/停用 + 素材写入同步 + 抽卡筛选解析 ----

    /** 标签列表：标签是结构定义（跨所有者共享），无 owner 维度；数量上限来自 muse_setting。 */
    public List<MuseTag> tags(String userId) {
        normalizeUser(userId);
        return repository.mapper(MuseTagMapper.class).list(setting("tag.list.limit.max"));
    }

    public MuseTag createTag(String name, String userId) {
        normalizeUser(userId);
        String clean = validatedTagName(name);
        MuseTagMapper mapper = repository.mapper(MuseTagMapper.class);
        if (mapper.findByName(clean) != null) throw new IllegalArgumentException("已存在同名标签: " + clean);
        MuseTag tag = new MuseTag();
        tag.setId(UUID.randomUUID().toString());
        tag.setName(clean);
        tag.setStatus(MuseTagMapper.STATUS_ACTIVE);
        tag.setCreatedAt(LocalDateTime.now());
        try {
            mapper.insert(tag);
        } catch (RuntimeException failure) {
            if (isDuplicateKey(failure)) throw new IllegalArgumentException("已存在同名标签: " + clean);
            throw failure;
        }
        return tag;
    }

    public MuseTag renameTag(String id, String name, String userId) {
        normalizeUser(userId);
        requireLiveTag(id);
        String clean = validatedTagName(name);
        MuseTagMapper mapper = repository.mapper(MuseTagMapper.class);
        try {
            if (mapper.updateName(id.trim(), clean) != 1) throw new IllegalArgumentException("标签不存在: " + id);
        } catch (RuntimeException failure) {
            if (isDuplicateKey(failure)) throw new IllegalArgumentException("已存在同名标签: " + clean);
            throw failure;
        }
        return mapper.findById(id.trim());
    }

    /** 合并：A 并入 B（A 置 MERGED 指向 B；B 必须 ACTIVE；沿链防环）。历史关联不物理迁移，读时归一。 */
    public MuseTag mergeTag(String id, String targetId, String userId) {
        normalizeUser(userId);
        MuseTag source = requireLiveTag(id);
        if (targetId == null || targetId.isBlank()) throw new IllegalArgumentException("合并目标标签 ID 不能为空");
        MuseTagMapper mapper = repository.mapper(MuseTagMapper.class);
        MuseTag target = mapper.findById(targetId.trim());
        if (target == null) throw new IllegalArgumentException("合并目标标签不存在: " + targetId);
        if (source.getId().equals(target.getId())) throw new IllegalArgumentException("标签不能合并到自身");
        if (!MuseTagMapper.STATUS_ACTIVE.equals(target.getStatus())) {
            throw new IllegalArgumentException("合并目标标签必须处于启用状态");
        }
        MuseTag cursor = target;
        int hops = 0;
        while (MuseTagMapper.STATUS_MERGED.equals(cursor.getStatus())) {
            if (++hops > 8 || cursor.getMergedInto() == null) throw new IllegalArgumentException("合并目标标签链异常");
            if (cursor.getMergedInto().equals(source.getId())) throw new IllegalArgumentException("合并会形成环路");
            cursor = mapper.findById(cursor.getMergedInto());
            if (cursor == null) throw new IllegalArgumentException("合并目标标签链缺失");
        }
        mapper.updateStatus(source.getId(), MuseTagMapper.STATUS_MERGED, target.getId());
        return mapper.findById(source.getId());
    }

    public MuseTag disableTag(String id, String userId) {
        normalizeUser(userId);
        requireLiveTag(id);
        repository.mapper(MuseTagMapper.class).updateStatus(id.trim(), MuseTagMapper.STATUS_DISABLED, null);
        return repository.mapper(MuseTagMapper.class).findById(id.trim());
    }

    public MuseTag restoreTag(String id, String userId) {
        normalizeUser(userId);
        requireTag(id);
        repository.mapper(MuseTagMapper.class).updateStatus(id.trim(), MuseTagMapper.STATUS_ACTIVE, null);
        return repository.mapper(MuseTagMapper.class).findById(id.trim());
    }

    private MuseTag requireTag(String id) {
        if (id == null || id.isBlank()) throw new IllegalArgumentException("标签 ID 不能为空");
        MuseTag tag = repository.mapper(MuseTagMapper.class).findById(id.trim());
        if (tag == null) throw new IllegalArgumentException("标签不存在: " + id);
        return tag;
    }

    /** 仅 ACTIVE 标签可改名/合并/停用：MERGED 行是历史归一指针，DISABLED 行已退出新语义。 */
    private MuseTag requireLiveTag(String id) {
        MuseTag tag = requireTag(id);
        if (!MuseTagMapper.STATUS_ACTIVE.equals(tag.getStatus())) {
            throw new IllegalArgumentException("仅启用状态的标签可执行该操作: " + tag.getName());
        }
        return tag;
    }

    private String validatedTagName(String raw) {
        int max = setting("material.tag.max.length");
        String name = raw == null ? "" : raw.trim();
        if (name.isEmpty() || name.length() > max) {
            throw new IllegalArgumentException("标签名必须为 1～" + max + " 个字符");
        }
        return name;
    }

    /**
     * 素材写入后的标签同步（V11）：冗余 tags 逗号串保持投影不变，同时落 muse_tag + muse_material_tag。
     * 三条写入路径统一走此方法（自定义素材/联网缓存/回退生成）；超长或空标签跳过，不阻断素材写入。
     */
    private void syncMaterialTags(String materialId, String tagsCsv) {
        if (materialId == null || materialId.isBlank()) return;
        MuseMaterialTagMapper linkMapper = repository.mapper(MuseMaterialTagMapper.class);
        linkMapper.deleteByMaterialId(materialId);
        if (tagsCsv == null || tagsCsv.isBlank()) return;
        int maxLen = setting("material.tag.max.length");
        Set<String> seen = new HashSet<>();
        for (String raw : tagsCsv.split(",")) {
            String tag = raw == null ? "" : raw.trim();
            if (tag.isEmpty() || tag.length() > maxLen || !seen.add(tag.toLowerCase(Locale.ROOT))) continue;
            linkMapper.insert(materialId, ensureTagRowId(tag));
        }
    }

    /** 按名称取标签 id，不存在则注册（系统写入路径复用任何状态的现行，写入不被标签状态阻断）。 */
    private String ensureTagRowId(String name) {
        MuseTagMapper mapper = repository.mapper(MuseTagMapper.class);
        MuseTag existing = mapper.findByName(name);
        if (existing != null) return existing.getId();
        MuseTag tag = new MuseTag();
        tag.setId(UUID.randomUUID().toString());
        tag.setName(name);
        tag.setStatus(MuseTagMapper.STATUS_ACTIVE);
        tag.setCreatedAt(LocalDateTime.now());
        try {
            mapper.insert(tag);
        } catch (RuntimeException failure) {
            if (isDuplicateKey(failure)) {
                MuseTag raced = mapper.findByName(name);
                if (raced != null) return raced.getId();
            }
            throw failure;
        }
        return tag.getId();
    }

    /**
     * 抽卡标签筛选解析：每个筛选名 → 归一 id 组（存活标签 + 沿链归入它的全部历史 id）。
     * 关联行不物理迁移（默认口径）：筛选新名必须命中已合并旧名的存量素材，
     * 因此按「整组 id」查关联取并集，组间再取交集（AND）。缺失/DISABLED 明确拒绝，不静默全池。
     */
    private List<Set<String>> resolveTagFilterGroups(List<String> names) {
        if (names == null || names.isEmpty()) return List.of();
        int max = setting("draw.tags.max.count");
        if (max <= 0) throw new IllegalArgumentException("标签筛选未启用");
        if (names.size() > max) throw new IllegalArgumentException("标签筛选最多 " + max + " 个");
        MuseTagMapper mapper = repository.mapper(MuseTagMapper.class);
        List<MuseTag> all = mapper.list(setting("tag.list.limit.max"));
        List<Set<String>> groups = new ArrayList<>();
        Set<String> seen = new HashSet<>();
        for (String raw : names) {
            String name = raw == null ? "" : raw.trim();
            if (name.isEmpty() || !seen.add(name.toLowerCase(Locale.ROOT))) continue;
            MuseTag tag = all.stream().filter(item -> item.getName().equals(name)).findFirst()
                    .orElseThrow(() -> new IllegalArgumentException("标签不存在: " + name));
            int hops = 0;
            while (MuseTagMapper.STATUS_MERGED.equals(tag.getStatus())) {
                if (++hops > 8 || tag.getMergedInto() == null) throw new IllegalArgumentException("标签合并链异常: " + name);
                MuseTag target = mapper.findById(tag.getMergedInto());
                if (target == null) throw new IllegalArgumentException("标签合并目标缺失: " + name);
                tag = target;
            }
            if (MuseTagMapper.STATUS_DISABLED.equals(tag.getStatus())) {
                throw new IllegalArgumentException("标签已停用: " + name);
            }
            // 归一 id 组 = 存活标签 + 全部沿链最终指向它的历史 id（含多级合并链；环路由跳数上限截断后自然不匹配）。
            Set<String> alias = new LinkedHashSet<>();
            alias.add(tag.getId());
            for (MuseTag candidate : all) {
                if (candidate.getId().equals(tag.getId())) continue;
                MuseTag cursor = candidate;
                int chain = 0;
                while (cursor != null && MuseTagMapper.STATUS_MERGED.equals(cursor.getStatus()) && chain <= 8) {
                    final String next = cursor.getMergedInto();
                    cursor = next == null ? null
                            : all.stream().filter(item -> item.getId().equals(next)).findFirst().orElse(null);
                    chain++;
                }
                if (cursor != null && tag.getId().equals(cursor.getId())) alias.add(candidate.getId());
            }
            groups.add(alias);
        }
        return groups;
    }

    /**
     * 多标签为 AND 语义：组内（一个筛选名的归一 id 组）并集、组间交集；
     * 空交集明确拒绝（MOD-02），不静默回全池。
     */
    private void applyTagFilter(List<MuseMaterial> pool, List<Set<String>> tagFilterGroups, MuseCategory category) {
        MuseMaterialTagMapper linkMapper = repository.mapper(MuseMaterialTagMapper.class);
        Set<String> linked = null;
        for (Set<String> group : tagFilterGroups) {
            List<String> ids = linkMapper.listMaterialIdsByTagIds(new ArrayList<>(group));
            if (linked == null) { linked = new HashSet<>(ids); } else { linked.retainAll(new HashSet<>(ids)); }
            if (linked.isEmpty()) break;
        }
        if (linked == null || linked.isEmpty()) {
            throw new IllegalArgumentException("分类「" + category.label() + "」与标签组合没有交集");
        }
        Set<String> keep = linked;
        pool.removeIf(item -> !keep.contains(item.getId()));
    }

    /** 偏好校验链：名称/目的/范围/模式/选择器/参数/备注逐项显式失败，阈值全部来自 muse_setting。 */
    private MusePreference validatedPreference(MusePreferenceInput input, String owner) {
        if (input == null) throw new IllegalArgumentException("偏好请求不能为空");
        if (input.name() == null || input.name().isBlank()) throw new IllegalArgumentException("偏好名称不能为空");
        String name = input.name().trim();
        int nameMax = setting("preference.name.max.length");
        if (name.length() > nameMax) throw new IllegalArgumentException("偏好名称最多 " + nameMax + " 个字符");
        if (input.purposeId() == null || input.purposeId().isBlank()) {
            throw new IllegalArgumentException("偏好必须指定所属抽卡目的，或使用 * 表示全局偏好");
        }
        String purposeId = input.purposeId().trim();
        if (!GLOBAL_PURPOSE.equals(purposeId)) {
            MusePurpose purpose = requirePurpose(purposeId, owner);
            if (!purpose.isEnabled()) throw new IllegalArgumentException("抽卡目的已停用，无法挂靠偏好: " + purpose.getName());
            requireActiveProject(requireProject(purpose.getProjectId(), owner), "挂靠偏好");
        }
        String scope = input.scope() == null ? "" : input.scope().trim();
        if (!Set.of("global", "category").contains(scope)) {
            throw new IllegalArgumentException("偏好范围仅支持 global 或 category");
        }
        String category = "";
        if ("category".equals(scope)) {
            if (input.category() == null || input.category().isBlank()) {
                throw new IllegalArgumentException("范围为 category 时必须指定分类");
            }
            category = catalog.category(input.category().trim()).id();
        }
        String mode = input.mode() == null ? "" : input.mode().trim();
        if (!Set.of("whitelist", "exclude", "weight").contains(mode)) {
            throw new IllegalArgumentException("偏好模式仅支持 whitelist、exclude 或 weight");
        }
        MusePreferenceInput.Selector selector = input.selector();
        if (selector == null) throw new IllegalArgumentException("偏好选择器不能为空");
        int selectorMax = setting("preference.selector.max.entries");
        Set<String> uniqueEntries = new LinkedHashSet<>();
        if (selector.entryIds() != null) {
            for (String raw : selector.entryIds()) {
                if (raw == null || raw.isBlank()) throw new IllegalArgumentException("词条 ID 不能为空");
                if (!uniqueEntries.add(raw.trim())) throw new IllegalArgumentException("词条不能重复选择: " + raw.trim());
            }
        }
        List<String> tagInclude = cleanSelectorTags(selector.tagRule() == null ? null : selector.tagRule().include(), selectorMax);
        List<String> tagExclude = cleanSelectorTags(selector.tagRule() == null ? null : selector.tagRule().exclude(), selectorMax);
        if (uniqueEntries.size() > selectorMax) throw new IllegalArgumentException("单条偏好最多关联 " + selectorMax + " 个词条");
        if (tagInclude.size() + tagExclude.size() > selectorMax) {
            throw new IllegalArgumentException("标签规则最多 " + selectorMax + " 个标签");
        }
        if (uniqueEntries.isEmpty() && tagInclude.isEmpty() && tagExclude.isEmpty()) {
            throw new IllegalArgumentException("选择器不能为空：至少提供词条 ID 或标签规则中的一项");
        }
        for (String entryId : uniqueEntries) requireAccessibleMaterial(entryId, owner);
        MusePreferenceInput.Params params = input.params() == null
                ? new MusePreferenceInput.Params(null, null, null, null, null) : input.params();
        boolean strict = params.strict() == null || params.strict();
        String combine = null;
        Double boost = null;
        Double decay = null;
        Double cap = null;
        if ("whitelist".equals(mode)) {
            rejectWeightParams(params);
            combine = params.combine() == null ? "intersect" : params.combine().trim();
            if (!Set.of("intersect", "union").contains(combine)) {
                throw new IllegalArgumentException("白名单组合方式仅支持 intersect 或 union");
            }
        } else if ("exclude".equals(mode)) {
            rejectWeightParams(params);
            if (params.combine() != null) throw new IllegalArgumentException("仅白名单模式支持 combine 参数");
        } else {
            if (params.strict() != null) throw new IllegalArgumentException("仅白名单/排除模式支持 strict 参数");
            if (params.combine() != null) throw new IllegalArgumentException("仅白名单模式支持 combine 参数");
            double weightMin = setting("preference.weight.min") / 1000.0;
            double weightMax = setting("preference.weight.max") / 1000.0;
            double capMax = setting("preference.cap.max") / 1000.0;
            boost = params.boost() == null ? 1.0 : params.boost();
            decay = params.decay() == null ? 1.0 : params.decay();
            cap = params.cap() == null ? capMax : params.cap();
            if (boost < 1.0 || boost > weightMax) {
                throw new IllegalArgumentException("boost 必须在 1.0～" + weightMax + " 之间");
            }
            if (decay < weightMin || decay > 1.0) {
                throw new IllegalArgumentException("decay 必须在 " + weightMin + "～1.0 之间");
            }
            if (cap < weightMin || cap > capMax) {
                throw new IllegalArgumentException("cap 必须在 " + weightMin + "～" + capMax + " 之间");
            }
        }
        String note = null;
        if (input.note() != null && !input.note().isBlank()) {
            note = input.note().trim();
            int noteMax = setting("preference.note.max.length");
            if (note.length() > noteMax) throw new IllegalArgumentException("偏好备注最多 " + noteMax + " 个字符");
        }
        MusePreference preference = new MusePreference();
        preference.setPurposeId(purposeId);
        preference.setName(name);
        preference.setScope(scope);
        preference.setCategory(category);
        preference.setMode(mode);
        preference.setSelectorJson(writeJson(new MusePreferenceInput.Selector(new ArrayList<>(uniqueEntries),
                tagInclude.isEmpty() && tagExclude.isEmpty() ? null : new MusePreferenceInput.TagRule(tagInclude, tagExclude))));
        preference.setParamsJson(writeJson(new MusePreferenceInput.Params(strict, combine, boost, decay, cap)));
        preference.setEnabled(input.enabled() == null || input.enabled());
        preference.setPriority(input.priority() == null ? 0 : input.priority());
        preference.setNote(note);
        return preference;
    }

    /** 权重参数只属于 weight 模式，其余模式提供即报配置错误（响亮失败，不静默忽略）。 */
    private static void rejectWeightParams(MusePreferenceInput.Params params) {
        if (params.boost() != null || params.decay() != null || params.cap() != null) {
            throw new IllegalArgumentException("仅 weight 模式支持权重参数（boost/decay/cap）");
        }
    }

    private List<String> cleanSelectorTags(List<String> tags, int selectorMax) {
        List<String> result = new ArrayList<>();
        if (tags == null) return result;
        for (String raw : tags) {
            if (raw == null || raw.isBlank()) throw new IllegalArgumentException("标签不能为空");
            String tag = raw.trim();
            if (tag.contains(",") || tag.contains("\n") || tag.contains("\r")) {
                throw new IllegalArgumentException("标签不能包含逗号或换行: " + tag);
            }
            result.add(tag);
        }
        return result;
    }

    private Map<String, Object> preferenceApi(MusePreference preference) {
        Map<String, Object> item = new LinkedHashMap<>();
        item.put("id", preference.getId());
        item.put("purposeId", preference.getPurposeId());
        item.put("name", preference.getName());
        item.put("scope", preference.getScope());
        item.put("category", preference.getCategory().isEmpty() ? null : preference.getCategory());
        item.put("mode", preference.getMode());
        item.put("selector", readJson(preference.getSelectorJson()));
        item.put("params", readJson(preference.getParamsJson()));
        item.put("enabled", preference.isEnabled());
        item.put("priority", preference.getPriority());
        item.put("note", preference.getNote());
        item.put("createdAt", preference.getCreatedAt());
        item.put("updatedAt", preference.getUpdatedAt());
        return item;
    }

    /** 偏好装载：缺省取该目的（或全局 *）全部启用偏好；显式 preferenceIds 收窄并校验适用性（反枚举统一 400）。 */
    private List<MusePreferenceResolver.Loaded> loadPreferences(String owner, String purposeId,
                                                                List<String> requestedIds, List<String> warnings) {
        MusePreferenceMapper mapper = repository.mapper(MusePreferenceMapper.class);
        String drawPurpose = purposeId == null ? GLOBAL_PURPOSE : purposeId;
        List<MusePreference> rows = new ArrayList<>();
        if (requestedIds == null) {
            rows.addAll(mapper.listEnabledForDraw(owner, drawPurpose));
        } else {
            Set<String> seen = new LinkedHashSet<>();
            for (String raw : requestedIds) {
                if (raw == null || raw.isBlank()) throw new IllegalArgumentException("偏好 ID 不能为空");
                String id = raw.trim();
                if (!seen.add(id)) throw new IllegalArgumentException("偏好不能重复选择: " + id);
                MusePreference preference = mapper.findById(id, owner);
                if (preference == null || !preference.isEnabled() || !applicableTo(preference, drawPurpose)) {
                    throw new IllegalArgumentException("偏好不存在、已停用或不适用于本次抽卡: " + id);
                }
                rows.add(preference);
            }
        }
        List<MusePreferenceResolver.Loaded> loaded = new ArrayList<>();
        for (MusePreference row : rows) loaded.add(parsePreference(row, owner, warnings));
        return loaded;
    }

    private static boolean applicableTo(MusePreference preference, String drawPurpose) {
        return GLOBAL_PURPOSE.equals(preference.getPurposeId()) || preference.getPurposeId().equals(drawPurpose);
    }

    /** 库行 → 解析定义：剔除已失效词条（素材删除/缓存刷新后引用悬空）并写 warning；权重参数按当前设置钳制。 */
    private MusePreferenceResolver.Loaded parsePreference(MusePreference row, String owner, List<String> warnings) {
        MusePreferenceInput.Selector selector = readJson(row.getSelectorJson(), MusePreferenceInput.Selector.class);
        MusePreferenceInput.Params params = readJson(row.getParamsJson(), MusePreferenceInput.Params.class);
        Set<String> entryIds = new LinkedHashSet<>();
        int dead = 0;
        if (selector.entryIds() != null) {
            for (String id : selector.entryIds()) {
                MuseMaterial material = repository.mapper(MuseMaterialMapper.class).findById(id);
                if (material == null || ("custom".equals(material.getSource())
                        && !ownerUser(material.getOwnerUserId()).equals(ownerUser(owner)))) {
                    dead++;
                    continue;
                }
                entryIds.add(id);
            }
        }
        if (dead > 0) {
            warnings.add("偏好「" + row.getName() + "」有 " + dead + " 个词条已失效，抽卡时已忽略");
            if (selector.entryIds() != null && dead * 2 > selector.entryIds().size()) {
                warnings.add("偏好「" + row.getName() + "」过半词条已失效，建议清理选择器");
            }
        }
        List<String> tagInclude = selector.tagRule() == null || selector.tagRule().include() == null
                ? List.of() : selector.tagRule().include();
        List<String> tagExclude = selector.tagRule() == null || selector.tagRule().exclude() == null
                ? List.of() : selector.tagRule().exclude();
        double weightMin = setting("preference.weight.min") / 1000.0;
        double weightMax = setting("preference.weight.max") / 1000.0;
        double capMax = setting("preference.cap.max") / 1000.0;
        double boost = params.boost() == null ? 1.0 : params.boost();
        double decay = params.decay() == null ? 1.0 : params.decay();
        double cap = params.cap() == null ? capMax : params.cap();
        WeightClamps clamps = weightClamps(boost, decay, cap, weightMin, weightMax, capMax);
        return new MusePreferenceResolver.Loaded(row.getId(), row.getName(), row.getPurposeId(), row.getScope(),
                row.getCategory(), row.getMode(), entryIds, tagInclude, tagExclude,
                params.strict() == null || params.strict(), "union".equals(params.combine()),
                clamps.boost(), clamps.decay(), clamps.cap(),
                row.getPriority(), row.getCreatedAt());
    }

    /** 权重钳制记录：boost∈[1,weightMax]、decay∈[weightMin,1]、cap∈[weightMin,min(capMax,weightMax)]。 */
    record WeightClamps(double boost, double decay, double cap) { }

    /**
     * 权重钳制（parsePreference 与 CLI S4 oracle 夹具共用同一实现，避免双侧漂移）：
     * boost≥1 只增、decay≤1 只减、cap 双重上限；单位均为「倍」。
     */
    static WeightClamps weightClamps(double boost, double decay, double cap,
                                     double weightMin, double weightMax, double capMax) {
        return new WeightClamps(
                Math.min(Math.max(boost, 1.0), weightMax),
                Math.min(Math.max(decay, weightMin), 1.0),
                Math.min(Math.max(cap, weightMin), Math.min(capMax, weightMax)));
    }

    /** 全序裁决（设计 §6.1）：分类级 > 全局级；同级 priority 降序、created_at 升序、id 字典序。
     * 包私有静态：在线路径与 CLI S4 oracle 夹具共用。 */
    static List<MusePreferenceResolver.Loaded> chainFor(List<MusePreferenceResolver.Loaded> loaded,
                                                                    String categoryId) {
        List<MusePreferenceResolver.Loaded> chain = new ArrayList<>();
        for (MusePreferenceResolver.Loaded pref : loaded) {
            if (!"category".equals(pref.scope()) || categoryId.equals(pref.category())) chain.add(pref);
        }
        chain.sort(Comparator.<MusePreferenceResolver.Loaded>comparingInt(pref ->
                        "category".equals(pref.scope()) ? 0 : 1)
                .thenComparing(pref -> -pref.priority())
                .thenComparing(MusePreferenceResolver.Loaded::createdAt)
                .thenComparing(MusePreferenceResolver.Loaded::id));
        return chain;
    }

    /** 单条偏好生效记录 → API/指纹摘要映射（在线路径与 CLI S4 oracle 夹具共用）。 */
    static Map<String, Object> appliedMap(MusePreferenceResolver.Applied applied) {
        Map<String, Object> item = new LinkedHashMap<>();
        item.put("id", applied.id());
        item.put("name", applied.name());
        item.put("mode", applied.mode());
        item.put("scope", applied.scope());
        item.put("category", applied.category());
        item.put("effect", applied.effect());
        item.put("matchedCount", applied.matchedCount());
        return item;
    }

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
        String comboId = request.comboId() == null || request.comboId().isBlank() ? null : request.comboId().trim();
        String purposeId = request.purposeId() == null || request.purposeId().isBlank()
                ? null : request.purposeId().trim();
        boolean directCategories = request.categories() != null && !request.categories().isEmpty();
        boolean tagFiltered = request.tags() != null && !request.tags().isEmpty();
        boolean prefSpecified = request.preferenceIds() != null && !request.preferenceIds().isEmpty();
        if (comboId != null) {
            // 组合通道（V13/P2）：与 categories/purposeId/tags 互斥；偏好复合裁决属协调规则引擎（Q3 拍板不做），同样拒绝。
            if (directCategories) throw new IllegalArgumentException("组合通道与直传分类互斥：请二选一");
            if (purposeId != null) throw new IllegalArgumentException("组合通道与抽卡目的互斥：请二选一");
            if (tagFiltered) throw new IllegalArgumentException("组合通道与标签筛选互斥：槽位 tagFilter 已定池");
            if (prefSpecified) throw new IllegalArgumentException("组合通道暂不接入偏好链：偏好语义锚定目的，复合裁决随协调引擎定义");
            return drawCombo(request, owner, comboId);
        }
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
                List.copyOf(appliedPreferences),
                history.getComboId(),
                history.getComboSnapshotJson() == null ? null : readJson(history.getComboSnapshotJson()));
    }

    /**
     * 组合通道（V13/P2）：槽位池装载 → slot_seed 派生 → 槽内均匀无放回抽取 → 单组组合卡 + 快照/指纹落库。
     * 槽位候选来源（D7）：entryIds 显式词条优先；否则 categoryId 启用池；再按槽位 tagFilter（include 命中保留、exclude 命中剔除）。
     * slot_seed(i) = SHA-256("combo-seed-v1|seed|comboId|slotIndex") 截断 8 字节（D5）；
     * combo_fingerprint = SHA-256(combo 快照 JSON + 各槽位定义与池摘要)（D6，P2 无风格项）。
     * 一次组合抽卡 = 一组组合卡（groups 单组，items 按槽位序展开并带 slotName）；request.count 固定 1。
     */
    private MuseDrawResult drawCombo(MuseDrawRequest request, String owner, String comboId) {
        if (request.count() != 1) {
            throw new IllegalArgumentException("组合通道每次抽取一组组合卡，count 固定为 1");
        }
        MuseComboMapper comboMapper = repository.mapper(MuseComboMapper.class);
        MuseCombo combo = comboMapper.findById(comboId, owner);
        if (combo == null) throw new IllegalArgumentException("组合不存在或无权访问: " + comboId);
        if (COMBO_DISABLED.equals(combo.getStatus())) {
            throw new IllegalArgumentException("组合已停用: " + combo.getName());
        }
        List<MuseComboSlot> slots = comboMapper.listSlots(comboId);
        if (slots.isEmpty()) throw new IllegalArgumentException("组合「" + combo.getName() + "」没有槽位");

        String format = request.format() == null || request.format().isBlank() ? "markdown" : request.format().trim().toLowerCase(Locale.ROOT);
        if (!Set.of("markdown", "json", "text").contains(format)) throw new IllegalArgumentException("输出格式仅支持 markdown、json、text");
        if (request.online()) throw new IllegalArgumentException("组合通道暂不支持联网补全：请预先刷新词条或使用 offline 抽卡");
        long seed = request.seed() == null ? entropy.nextLong() : request.seed();

        MuseMaterialTagMapper linkMapper = repository.mapper(MuseMaterialTagMapper.class);
        Map<Integer, List<MuseMaterial>> slotPools = new LinkedHashMap<>();
        for (MuseComboSlot slot : slots) {
            slotPools.put(slot.getSlotIndex(), buildSlotPool(slot, owner, linkMapper));
        }
        // 抽取核心（池排序/池不足校验/子种子/洗牌/快照/指纹）抽为包私有静态 comboTake：
        // 在线 drawCombo 与 CLI S6 oracle 夹具共用同一实现（反第二真源）。
        MuseService.ComboTakeResult take = comboTake(seed, combo, slots, slotPools);
        String snapshotJson = take.snapshotJson();
        List<MuseDrawGroup> groups = List.of(new MuseDrawGroup(1, take.items()));
        String id = UUID.randomUUID().toString();
        List<MuseCategory> categories = take.categoryIds().stream().map(catalog::category).toList();
        Map<String, String> kinds = new LinkedHashMap<>();
        for (MuseCategory category : categories) kinds.put(category.id(), category.contentKind());
        // 文本渲染沿用分类标注；组合卡槽位信息由 slotName 承载（桌面端 P4 按槽分区渲染）。
        String content = MuseFormatter.render(id, groups, format, json, categoryLabels(categories), kinds);
        String fingerprint = take.fingerprint();
        LocalDateTime createdAt = LocalDateTime.now();
        MuseDraw history = new MuseDraw();
        history.setId(id);
        history.setUserId(owner);
        history.setCategoriesJson(writeJson(take.categoryIds()));
        history.setGroupsJson(writeJson(groups));
        history.setFormat(format);
        history.setContent(content);
        history.setSeed(seed);
        history.setFavorite(false);
        history.setAlgorithm(DRAW_ALGORITHM_COMBO);
        history.setCatalogFingerprint(fingerprint);
        history.setComboId(combo.getId());
        history.setComboSnapshotJson(snapshotJson);
        history.setCreatedAt(createdAt);
        repository.mapper(MuseDrawMapper.class).insert(history);
        return new MuseDrawResult(id, groups, format, content, List.of(), createdAt, seed,
                false, null, history.getAlgorithm(), fingerprint, null, null, null, List.of(),
                history.getComboId(), readJson(history.getComboSnapshotJson()));
    }

    /**
     * 组合抽卡核心产物（CLI S6 oracle 夹具与在线 drawCombo 共用，反第二真源）：
     * items 按槽序平铺且 slotName 已设；snapshotJson 与在线落库的组合快照逐字节一致；
     * fingerprint 为 combo_fingerprint（D6）；categoryIds 为去重后的槽位分类（首现顺序）。
     */
    record ComboTakeResult(List<MuseMaterial> items, String snapshotJson, String fingerprint,
                           List<String> categoryIds) { }

    /**
     * 组合抽卡核心（包私有静态：在线 drawCombo 与 CLI S6 oracle 夹具共用同一实现，
     * Rust 移植见 muse-core offline/combo.rs，回放夹具 evals/combo-draw-vectors.json）：
     * 每槽——候选池按词条 ID 排序 → 池不足抛既有 IllegalArgumentException 文案 →
     * slotSeed(seed, comboId, slotIndex) 派生独立 Random → 降序 Fisher-Yates 取前 count
     * → 置 slotName → categoryIds 去重追加；随后组合快照 LinkedHashMap 序列化 + comboFingerprint。
     *
     * <p>快照六键恒写（slotIndex/name/categoryId/tagFilter/entryIds/count），tagFilter 与 entryIds
     * 对存储态 null 显式写 null（Jackson 默认含 null；与 comboApi 列表回显「空侧省略键」不同源，
     * 以 draw 快照为准）。
     *
     * @param slotPools 调用方按 buildSlotPool 口径预收集的槽位候选池（键 = slotIndex，值可为未排序列表）
     */
    static ComboTakeResult comboTake(long seed, MuseCombo combo, List<MuseComboSlot> slots,
                                    Map<Integer, List<MuseMaterial>> slotPools) {
        List<MuseMaterial> flat = new ArrayList<>();
        List<String> categoryIds = new ArrayList<>();
        List<Map<String, Object>> slotSnapshots = new ArrayList<>();
        for (MuseComboSlot slot : slots) {
            List<MuseMaterial> pool = slotPools.get(slot.getSlotIndex());
            if (pool == null) pool = new ArrayList<>();
            pool.sort(Comparator.comparing(MuseMaterial::getId));
            if (pool.size() < slot.getCount()) {
                throw new IllegalArgumentException("槽位「" + slot.getName() + "」仅有 " + pool.size()
                        + " 个候选词条，无法无重复抽取 " + slot.getCount() + " 张；请调整槽位或补充词条");
            }
            RandomGenerator slotRandom = new Random(slotSeed(seed, combo.getId(), slot.getSlotIndex()));
            List<MuseMaterial> shuffled = new ArrayList<>(pool);
            shuffle(shuffled, slotRandom);
            List<MuseMaterial> picked = new ArrayList<>(shuffled.subList(0, slot.getCount()));
            if (slot.getCategoryId() != null && !slot.getCategoryId().isBlank() && !categoryIds.contains(slot.getCategoryId())) {
                categoryIds.add(slot.getCategoryId());
            }
            for (MuseMaterial item : picked) {
                item.setSlotName(slot.getName());
                flat.add(item);
            }
            Map<String, Object> slotSnapshot = new LinkedHashMap<>();
            slotSnapshot.put("slotIndex", slot.getSlotIndex());
            slotSnapshot.put("name", slot.getName());
            slotSnapshot.put("categoryId", slot.getCategoryId());
            slotSnapshot.put("tagFilter", slot.getTagFilterJson() == null ? null : readSnapshotJson(slot.getTagFilterJson()));
            slotSnapshot.put("entryIds", slot.getEntryIdsJson() == null ? null : readSnapshotJson(slot.getEntryIdsJson()));
            slotSnapshot.put("count", slot.getCount());
            slotSnapshots.add(slotSnapshot);
        }

        Map<String, Object> snapshot = new LinkedHashMap<>();
        snapshot.put("id", combo.getId());
        snapshot.put("name", combo.getName());
        snapshot.put("description", combo.getDescription());
        snapshot.put("status", combo.getStatus());
        snapshot.put("slots", slotSnapshots);
        String snapshotJson = writeSnapshotJson(snapshot);
        return new ComboTakeResult(List.copyOf(flat), snapshotJson,
                comboFingerprint(snapshotJson, slots, slotPools), List.copyOf(categoryIds));
    }

    /** 组合快照静态序列化（APPLIED_JSON 同范式）：快照仅含字符串/整数/列表/映射/null，与实例 json 配置输出逐字节等价。 */
    private static final ObjectMapper COMBO_SNAPSHOT_JSON = new ObjectMapper();
    private static String writeSnapshotJson(Object value) {
        try { return COMBO_SNAPSHOT_JSON.writeValueAsString(value); }
        catch (JsonProcessingException failure) { throw new IllegalStateException("组合快照序列化失败", failure); }
    }
    private static Object readSnapshotJson(String value) {
        try { return COMBO_SNAPSHOT_JSON.readValue(value, new TypeReference<Object>() { }); }
        catch (JsonProcessingException failure) { throw new IllegalStateException("组合快照解析失败", failure); }
    }
    /** 槽位候选池构建（D7）：entryIds 显式词条（过滤停用）优先；否则分类启用池；再按槽位 tagFilter include/exclude 过滤。 */
    private List<MuseMaterial> buildSlotPool(MuseComboSlot slot, String owner, MuseMaterialTagMapper linkMapper) {
        List<MuseMaterial> pool;
        if (slot.getEntryIdsJson() != null) {
            @SuppressWarnings("unchecked") List<String> entryIds = (List<String>) readJson(slot.getEntryIdsJson());
            if (entryIds != null && !entryIds.isEmpty()) {
                MuseMaterialMapper materialMapper = repository.mapper(MuseMaterialMapper.class);
                pool = new ArrayList<>();
                for (String entryId : entryIds) {
                    MuseMaterial item = materialMapper.findById(entryId);
                    // 显式词条按 V12 语义过滤停用：停用词条退出抽卡池（管理视图仍可见）。
                    if (item != null && item.getOwnerUserId() != null
                            && (owner.isEmpty() || owner.equals(item.getOwnerUserId()) || item.getOwnerUserId().isEmpty())
                            && !"DISABLED".equals(item.getStatus())) {
                        pool.add(item);
                    }
                }
            } else {
                pool = new ArrayList<>();
            }
        } else if (slot.getCategoryId() != null && !slot.getCategoryId().isBlank()) {
            pool = new ArrayList<>(enabledMaterials(slot.getCategoryId(), owner));
        } else {
            pool = new ArrayList<>();
        }
        if (slot.getTagFilterJson() != null) {
            @SuppressWarnings("unchecked") Map<String, List<String>> filter =
                    (Map<String, List<String>>) readJson(slot.getTagFilterJson());
            if (filter != null) {
                List<String> include = filter.get("include");
                List<String> exclude = filter.get("exclude");
                if (include != null && !include.isEmpty()) {
                    Set<String> matched = new HashSet<>(linkMapper.listMaterialIdsByTagIds(include));
                    pool.removeIf(item -> !matched.contains(item.getId()));
                }
                if (exclude != null && !exclude.isEmpty()) {
                    Set<String> excluded = new HashSet<>(linkMapper.listMaterialIdsByTagIds(exclude));
                    pool.removeIf(item -> excluded.contains(item.getId()));
                }
            }
        }
        return pool;
    }

    /** slot_seed(i)（D5）：SHA-256("combo-seed-v1|seed|comboId|slotIndex") 前 8 字节，确定性派生槽位子种子。 */
    private static long slotSeed(long seed, String comboId, int slotIndex) {
        try {
            MessageDigest digest = MessageDigest.getInstance("SHA-256");
            digest.update(("combo-seed-v1|" + seed + "|" + comboId + "|" + slotIndex).getBytes(StandardCharsets.UTF_8));
            byte[] hash = digest.digest();
            long value = 0;
            for (int index = 0; index < 8; index++) value = (value << 8) | (hash[index] & 0xffL);
            return value;
        } catch (java.security.NoSuchAlgorithmException impossible) {
            throw new IllegalStateException(impossible);
        }
    }

    /** combo_fingerprint（D6）：SHA-256(combo 快照 JSON + 各槽位定义 + 各槽位候选池词条摘要)。 */
    private static String comboFingerprint(String snapshotJson, List<MuseComboSlot> slots,
                                           Map<Integer, List<MuseMaterial>> slotPools) {
        try {
            MessageDigest digest = MessageDigest.getInstance("SHA-256");
            updateDigest(digest, snapshotJson);
            for (MuseComboSlot slot : slots) {
                updateDigest(digest, String.valueOf(slot.getSlotIndex()));
                updateDigest(digest, slot.getName());
                updateDigest(digest, slot.getCategoryId() == null ? "" : slot.getCategoryId());
                updateDigest(digest, slot.getEntryIdsJson() == null ? "" : slot.getEntryIdsJson());
                updateDigest(digest, slot.getTagFilterJson() == null ? "" : slot.getTagFilterJson());
                updateDigest(digest, String.valueOf(slot.getCount()));
                for (MuseMaterial item : slotPools.getOrDefault(slot.getSlotIndex(), List.of())) {
                    updateDigest(digest, item.getId());
                    updateDigest(digest, item.getName());
                    updateDigest(digest, item.getSummary());
                    updateDigest(digest, item.getTags());
                }
            }
            return HexFormat.of().formatHex(digest.digest());
        } catch (java.security.NoSuchAlgorithmException impossible) {
            throw new IllegalStateException(impossible);
        }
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
        item.put("prefSnapshot", draw.getPrefSnapshotJson() == null ? null : readJson(draw.getPrefSnapshotJson()));
        item.put("comboId", draw.getComboId());
        item.put("comboSnapshot", draw.getComboSnapshotJson() == null ? null : readJson(draw.getComboSnapshotJson()));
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
