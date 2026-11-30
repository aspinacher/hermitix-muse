package com.hermitix.muse.service;

import com.fasterxml.jackson.core.JsonProcessingException;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.hermitix.muse.model.MuseDrawGroup;
import com.hermitix.muse.model.MuseMaterial;

import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

final class MuseFormatter {
    private MuseFormatter() { }
    /** labels：分类 ID → 显示名（来自 muse_category）；未知分类回退为分类 ID 本身。 */
    static String render(String drawId, List<MuseDrawGroup> groups, String format, ObjectMapper json, Map<String, String> labels) {
        return render(drawId, groups, format, json, labels, Map.of());
    }
    /** kinds：分类 ID → 内容属性（real/fiction），决定档案小节标题语义；缺省不输出档案节。 */
    static String render(String drawId, List<MuseDrawGroup> groups, String format, ObjectMapper json,
                         Map<String, String> labels, Map<String, String> kinds) {
        return switch (format) {
            case "json" -> json(drawId, groups, json);
            case "markdown" -> markdown(groups, labels, kinds);
            case "text" -> text(groups, labels, kinds);
            default -> throw new IllegalArgumentException("不支持的输出格式: " + format);
        };
    }
    /** 档案六项的有序展示标题：虚构类按人物档案原义，真实类按语义映射后的通用名。 */
    private static List<String> archiveTitles(Map<String, String> kinds, String categoryId) {
        return "fiction".equals(kinds.get(categoryId))
                ? List.of("外貌", "性格", "背景经历", "能力技能", "习惯偏好", "人际关系")
                : List.of("形态样貌", "气质特征", "历史沿革", "用途看点", "时节习性", "文化关联");
    }
    private static List<String> archiveValues(MuseMaterial item) {
        // Arrays.asList 允许 null 元素：档案字段可空，有值才展示
        return java.util.Arrays.asList(item.getAppearance(), item.getPersonality(), item.getBackground(),
                item.getAbilities(), item.getHabits(), item.getRelations());
    }
    private static boolean hasArchive(MuseMaterial item) {
        return archiveValues(item).stream().anyMatch(v -> v != null && !v.isBlank());
    }
    private static String json(String drawId, List<MuseDrawGroup> groups, ObjectMapper mapper) {
        try {
            Map<String, Object> root = new LinkedHashMap<>();
            root.put("drawId", drawId);
            root.put("groups", groups);
            return mapper.writerWithDefaultPrettyPrinter().writeValueAsString(root);
        } catch (JsonProcessingException failure) {
            throw new IllegalStateException("抽卡结果 JSON 序列化失败", failure);
        }
    }
    private static String label(Map<String, String> labels, String categoryId) {
        return labels.getOrDefault(categoryId, categoryId);
    }
    private static String markdown(List<MuseDrawGroup> groups, Map<String, String> labels, Map<String, String> kinds) {
        StringBuilder out = new StringBuilder();
        for (MuseDrawGroup group : groups) {
            out.append("# 灵感组合 ").append(group.index()).append("\n\n");
            for (MuseMaterial item : group.items()) {
                out.append("## ").append(label(labels, item.getCategory())).append('\n');
                out.append("**").append(item.getName()).append("**\n\n").append(item.getSummary()).append("\n\n");
                if (!item.getTagList().isEmpty()) out.append("- 标签：").append(String.join("、", item.getTagList())).append('\n');
                if (hasArchive(item)) {
                    List<String> titles = archiveTitles(kinds, item.getCategory());
                    List<String> values = archiveValues(item);
                    for (int i = 0; i < titles.size(); i++) {
                        String value = values.get(i);
                        if (value != null && !value.isBlank()) out.append("- ").append(titles.get(i)).append("：").append(value).append('\n');
                    }
                }
                if (item.getSourceUrl() != null) out.append("- 来源：[").append(item.getSource()).append("](").append(item.getSourceUrl()).append(")\n");
                out.append('\n');
            }
        }
        return out.toString();
    }
    private static String text(List<MuseDrawGroup> groups, Map<String, String> labels, Map<String, String> kinds) {
        StringBuilder out = new StringBuilder();
        for (MuseDrawGroup group : groups) {
            out.append("灵感组合 ").append(group.index()).append('\n');
            for (MuseMaterial item : group.items()) {
                out.append('[').append(label(labels, item.getCategory())).append("] ")
                        .append(item.getName()).append('\n').append(item.getSummary()).append('\n');
                if (!item.getTagList().isEmpty()) out.append("标签：").append(String.join("、", item.getTagList())).append('\n');
                if (hasArchive(item)) {
                    List<String> titles = archiveTitles(kinds, item.getCategory());
                    List<String> values = archiveValues(item);
                    for (int i = 0; i < titles.size(); i++) {
                        String value = values.get(i);
                        if (value != null && !value.isBlank()) out.append(titles.get(i)).append('：').append(value).append('\n');
                    }
                }
                if (item.getSourceUrl() != null) out.append("来源：").append(item.getSource()).append(' ').append(item.getSourceUrl()).append('\n');
                out.append('\n');
            }
        }
        return out.toString();
    }
}
