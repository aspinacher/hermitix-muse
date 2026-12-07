package com.hermitix.muse.service;

import com.fasterxml.jackson.databind.ObjectMapper;
import com.hermitix.muse.mapper.MuseDrawMapper;
import com.hermitix.muse.model.MuseCategory;
import com.hermitix.muse.model.MuseDraw;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * 抽卡历史协作者：历史查询/收藏备注修改/删除 + 历史 API 投影 + 分类标签。
 * 2026-12-07 自 MuseService 拆出（规则 22）。MuseService 保留 HTTP 面委托并持有本协作者。
 */
final class MuseHistoryAdmin {
    private final MuseRepository repository;
    private final MuseRuntimeCatalog catalog;
    private final ObjectMapper json;

    MuseHistoryAdmin(MuseRepository repository, MuseRuntimeCatalog catalog, ObjectMapper json) {
        this.repository = repository;
        this.catalog = catalog;
        this.json = json;
    }

    private int setting(String key) { return catalog.settingInt(key); }

    private static String normalizeUser(String userId) {
        if (userId == null || userId.isBlank()) return "local";
        String clean = userId.trim();
        if (clean.length() > 64) throw new IllegalArgumentException("用户 ID 最多 64 个字符");
        return clean;
    }

    private <T> T readJson(String value) {
        try { return (T) json.readValue(value, Object.class); }
        catch (Exception failure) { throw new IllegalStateException("配置 JSON 解析失败", failure); }
    }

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

    Map<String, String> categoryLabels(List<MuseCategory> categories) {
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
}
