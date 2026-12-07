package com.hermitix.muse.service;

import com.hermitix.muse.mapper.MuseMaterialTagMapper;
import com.hermitix.muse.mapper.MuseTagMapper;
import com.hermitix.muse.model.MuseCategory;
import com.hermitix.muse.model.MuseMaterial;
import com.hermitix.muse.model.MuseTag;

import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.LinkedHashSet;
import java.sql.SQLException;
import java.time.LocalDateTime;
import java.util.UUID;
import java.util.Set;

/**
 * 标签管理协作者（V11）：结构化标签的列表/创建/改名/合并/停用/恢复、素材写入同步，
 * 以及抽卡标签筛选的解析与池裁剪。2026-12-07 自 MuseService 拆出（规则 22：单文件 ≤800 行）。
 * MuseService 经字段持有本协作者并委托；HTTP 面 API（museService.tags/createTag/...）保持不变。
 */
final class MuseTagAdmin {
    private final MuseRepository repository;
    private final MuseRuntimeCatalog catalog;

    MuseTagAdmin(MuseRepository repository, MuseRuntimeCatalog catalog) {
        this.repository = repository;
        this.catalog = catalog;
    }

    private int setting(String key) { return catalog.settingInt(key); }

    private static String normalizeUser(String userId) {
        if (userId == null || userId.isBlank()) return "local";
        String clean = userId.trim();
        if (clean.length() > 64) throw new IllegalArgumentException("用户 ID 最多 64 个字符");
        return clean;
    }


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
    void syncMaterialTags(String materialId, String tagsCsv) {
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
    String ensureTagRowId(String name) {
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
    List<Set<String>> resolveTagFilterGroups(List<String> names) {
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
    void applyTagFilter(List<MuseMaterial> pool, List<Set<String>> tagFilterGroups, MuseCategory category) {
        MuseMaterialTagMapper linkMapper = repository.mapper(MuseMaterialTagMapper.class);
        Set<String> linked = null;
        for (Set<String> group : tagFilterGroups) {
            List<String> ids = linkMapper.listMaterialIdsByTagIds(new ArrayList<>(group));
            if (linked == null) { linked = new HashSet<>(ids); } else { linked.retainAll(new HashSet<>(ids)); }
            if (linked.isEmpty()) break;
        }
        if (linked == null || linked.isEmpty()) {
            throw new IllegalArgumentException("分类「" + category.label() + "」与所选标签没有交集：请调整标签或换用抽卡目的");
        }
        Set<String> keep = linked;
        pool.removeIf(item -> !keep.contains(item.getId()));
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
}
