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
        return switch (format) {
            case "json" -> json(drawId, groups, json);
            case "markdown" -> markdown(groups, labels);
            case "text" -> text(groups, labels);
            default -> throw new IllegalArgumentException("不支持的输出格式: " + format);
        };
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
    private static String markdown(List<MuseDrawGroup> groups, Map<String, String> labels) {
        StringBuilder out = new StringBuilder();
        for (MuseDrawGroup group : groups) {
            out.append("# 灵感组合 ").append(group.index()).append("\n\n");
            for (MuseMaterial item : group.items()) {
                out.append("## ").append(label(labels, item.getCategory())).append('\n');
                out.append("**").append(item.getName()).append("**\n\n").append(item.getSummary()).append("\n\n");
                if (!item.getTagList().isEmpty()) out.append("- 标签：").append(String.join("、", item.getTagList())).append('\n');
                if (item.getSourceUrl() != null) out.append("- 来源：[").append(item.getSource()).append("](").append(item.getSourceUrl()).append(")\n");
                out.append('\n');
            }
        }
        return out.toString();
    }
    private static String text(List<MuseDrawGroup> groups, Map<String, String> labels) {
        StringBuilder out = new StringBuilder();
        for (MuseDrawGroup group : groups) {
            out.append("灵感组合 ").append(group.index()).append('\n');
            for (MuseMaterial item : group.items()) {
                out.append('[').append(label(labels, item.getCategory())).append("] ")
                        .append(item.getName()).append('\n').append(item.getSummary()).append('\n');
                if (!item.getTagList().isEmpty()) out.append("标签：").append(String.join("、", item.getTagList())).append('\n');
                if (item.getSourceUrl() != null) out.append("来源：").append(item.getSource()).append(' ').append(item.getSourceUrl()).append('\n');
                out.append('\n');
            }
        }
        return out.toString();
    }
}
