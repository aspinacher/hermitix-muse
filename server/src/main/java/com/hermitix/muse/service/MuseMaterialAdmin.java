package com.hermitix.muse.service;

import com.fasterxml.jackson.core.JsonProcessingException;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.hermitix.muse.mapper.MuseMaterialMapper;
import com.hermitix.muse.model.MuseCategory;
import com.hermitix.muse.model.MuseMaterial;
import com.hermitix.muse.model.MuseMaterialImportItem;
import com.hermitix.muse.model.MuseMaterialInput;
import com.hermitix.muse.model.MuseMaterialPage;
import com.hermitix.muse.model.MuseMaterialQuery;

import java.sql.SQLException;
import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.UUID;

/**
 * 词条（素材）管理协作者：分页查询/CRUD/状态切换/批量导入导出 + 输入校验链
 * （validatedMaterial/cleanArchive/ensureUniqueName）+ 素材池（allMaterials）+ 自定义词条校验。
 * 2026-12-07 自 MuseService 拆出（规则 22）。MuseService 保留 HTTP 面委托并持有本协作者。
 */
final class MuseMaterialAdmin {
    private final MuseRepository repository;
    private final MuseRuntimeCatalog catalog;
    private final ObjectMapper json;
    private final MuseTagAdmin tagAdmin;

    MuseMaterialAdmin(MuseRepository repository, MuseRuntimeCatalog catalog, ObjectMapper json, MuseTagAdmin tagAdmin) {
        this.repository = repository;
        this.catalog = catalog;
        this.json = json;
        this.tagAdmin = tagAdmin;
    }

    private int setting(String key) { return catalog.settingInt(key); }

    private static String normalizeUser(String userId) {
        if (userId == null || userId.isBlank()) return "local";
        String clean = userId.trim();
        if (clean.length() > 64) throw new IllegalArgumentException("用户 ID 最多 64 个字符");
        return clean;
    }

    private static String ownerUser(String value) { return value == null || value.isBlank() ? "local" : value.trim(); }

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

    private <T> T readJson(String value, Class<T> type) {
        try { return json.readValue(value, type); }
        catch (Exception failure) { throw new IllegalStateException("配置 JSON 解析失败", failure); }
    }

    private String writeJson(Object value) {
        try { return json.writeValueAsString(value); }
        catch (JsonProcessingException failure) { throw new IllegalStateException("配置 JSON 序列化失败", failure); }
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
        tagAdmin.syncMaterialTags(material.getId(), material.getTags());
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
        // 契约 MaterialInput：档案字段「可选，空视为不更新」——请求未提供（或传空串）的档案列保留原值，
        // 否则一次只改名称的 PUT 会把已填写的档案全部抹掉（无声数据丢失）。
        carryOverArchiveFields(existing, updated, input);
        ensureUniqueName(updated, existing.getId(), owner);
        int affected;
        try { affected = mapper.updateCustom(updated); }
        catch (RuntimeException failure) {
            if (isDuplicateKey(failure)) throw new IllegalArgumentException("同一分类已存在同名素材: " + updated.getName());
            throw failure;
        }
        if (affected != 1) throw new IllegalArgumentException("自定义素材不存在或无权修改: " + id);
        tagAdmin.syncMaterialTags(updated.getId(), updated.getTags());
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
                tagAdmin.syncMaterialTags(material.getId(), material.getTags());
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

    /** 档案字段「空视为不更新」：请求未提供（null）或传空串时，沿用库中原值。 */
    private static void carryOverArchiveFields(MuseMaterial existing, MuseMaterial updated, MuseMaterialInput input) {
        if (input.appearance() == null || input.appearance().isBlank()) updated.setAppearance(existing.getAppearance());
        if (input.personality() == null || input.personality().isBlank()) updated.setPersonality(existing.getPersonality());
        if (input.background() == null || input.background().isBlank()) updated.setBackground(existing.getBackground());
        if (input.abilities() == null || input.abilities().isBlank()) updated.setAbilities(existing.getAbilities());
        if (input.habits() == null || input.habits().isBlank()) updated.setHabits(existing.getHabits());
        if (input.relations() == null || input.relations().isBlank()) updated.setRelations(existing.getRelations());
        if (input.currentStatus() == null || input.currentStatus().isBlank()) updated.setCurrentStatus(existing.getCurrentStatus());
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

}
