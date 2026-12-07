package com.hermitix.muse.service;

import com.fasterxml.jackson.core.JsonProcessingException;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.hermitix.muse.mapper.MuseMaterialMapper;
import com.hermitix.muse.mapper.MusePreferenceMapper;
import com.hermitix.muse.model.MuseCategory;
import com.hermitix.muse.model.MuseMaterial;
import com.hermitix.muse.model.MusePreference;
import com.hermitix.muse.model.MusePreferenceInput;
import com.hermitix.muse.model.MusePurpose;

import java.sql.SQLException;
import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.UUID;

/**
 * 抽卡偏好协作者（V9）：偏好 CRUD、逐项显式校验链（validatedPreference）、池修饰应用
 * （applicableTo/weightClamps/chainFor/appliedMap）、loadPreferences 与 API 投影。
 * 2026-12-07 自 MuseService 拆出（规则 22）。MuseService 保留 HTTP 面委托并持有本协作者；
 * 工程/目的存在性与归属校验经注入的 MuseProjectGuard 完成（不复制归属规则）。
 */
final class MusePreferenceAdmin {
    private static final String GLOBAL_PURPOSE = "*";
    private final MuseRepository repository;
    private final MuseRuntimeCatalog catalog;
    private final ObjectMapper json;
    private final MuseProjectGuard guard;

    MusePreferenceAdmin(MuseRepository repository, MuseRuntimeCatalog catalog, ObjectMapper json, MuseProjectGuard guard) {
        this.repository = repository;
        this.catalog = catalog;
        this.json = json;
        this.guard = guard;
    }

    private int setting(String key) { return catalog.settingInt(key); }

    private static String normalizeUser(String userId) {
        if (userId == null || userId.isBlank()) return "local";
        String clean = userId.trim();
        if (clean.length() > 64) throw new IllegalArgumentException("用户 ID 最多 64 个字符");
        return clean;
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

    private Object readJson(String value) { return readJson(value, Object.class); }
    private <T> T readJson(String value, Class<T> type) {
        try { return json.readValue(value, type); }
        catch (Exception failure) { throw new IllegalStateException("配置 JSON 解析失败", failure); }
    }

    private String writeJson(Object value) {
        try { return json.writeValueAsString(value); }
        catch (JsonProcessingException failure) { throw new IllegalStateException("配置 JSON 序列化失败", failure); }
    }
    private static String ownerUser(String value) { return value == null || value.isBlank() ? "local" : value.trim(); }

    private void requireAccessibleMaterial(String id, String owner) {
        MuseMaterial material = repository.mapper(MuseMaterialMapper.class).findById(id);
        if (material == null || ("custom".equals(material.getSource())
                && !ownerUser(material.getOwnerUserId()).equals(ownerUser(owner)))) {
            throw new IllegalArgumentException("词条不存在或无权访问: " + id);
        }
    }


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
        MusePurpose purpose = guard.requirePurpose(preference.getPurposeId(), preference.getOwnerUserId());
        guard.requireActiveProject(guard.requireProject(purpose.getProjectId(), preference.getOwnerUserId()), action + "偏好");
    }

    /** 同一 owner + 目的 + 范围（scope+category）内偏好名称唯一；排除自身后仍冲突即拒绝。 */
    private void requireUniquePreferenceName(MusePreference candidate, String excludedId, MusePreferenceMapper mapper) {
        MusePreference conflict = mapper.findByName(candidate.getOwnerUserId(), candidate.getPurposeId(),
                candidate.getScope(), candidate.getCategory(), candidate.getName());
        if (conflict != null && !conflict.getId().equals(excludedId)) {
            throw new IllegalArgumentException("同一目的与范围内已存在同名偏好: " + candidate.getName());
        }
    }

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
            MusePurpose purpose = guard.requirePurpose(purposeId, owner);
            if (!purpose.isEnabled()) throw new IllegalArgumentException("抽卡目的已停用，无法挂靠偏好: " + purpose.getName());
            guard.requireActiveProject(guard.requireProject(purpose.getProjectId(), owner), "挂靠偏好");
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
    List<MusePreferenceResolver.Loaded> loadPreferences(String owner, String purposeId,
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
}
