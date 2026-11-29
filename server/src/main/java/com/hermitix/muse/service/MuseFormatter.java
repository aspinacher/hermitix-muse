package com.hermitix.muse.service;

import com.fasterxml.jackson.core.JsonProcessingException;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.hermitix.muse.model.MuseCategory;
import com.hermitix.muse.model.MuseDrawGroup;
import com.hermitix.muse.model.MuseMaterial;

import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

final class MuseFormatter {
    private MuseFormatter() { }
    static String render(String drawId, List<MuseDrawGroup> groups, String format, ObjectMapper json) {
        return switch (format) {
            case "json" -> json(drawId, groups, json);
            case "markdown" -> markdown(groups);
            case "text" -> text(groups);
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
    private static String markdown(List<MuseDrawGroup> groups) {
        StringBuilder out = new StringBuilder();
        for (MuseDrawGroup group : groups) {
            out.append("# 灵感组合 ").append(group.index()).append("\n\n");
            for (MuseMaterial item : group.items()) {
                out.append("## ").append(MuseCategory.fromId(item.getCategory()).label()).append('\n');
                out.append("**").append(item.getName()).append("**\n\n").append(item.getSummary()).append("\n\n");
                if (!item.getTagList().isEmpty()) out.append("- 标签：").append(String.join("、", item.getTagList())).append('\n');
                if (item.getSourceUrl() != null) out.append("- 来源：[").append(item.getSource()).append("](").append(item.getSourceUrl()).append(")\n");
                out.append('\n');
            }
        }
        return out.toString();
    }
    private static String text(List<MuseDrawGroup> groups) {
        StringBuilder out = new StringBuilder();
        for (MuseDrawGroup group : groups) {
            out.append("灵感组合 ").append(group.index()).append('\n');
            for (MuseMaterial item : group.items()) {
                out.append('[').append(MuseCategory.fromId(item.getCategory()).label()).append("] ")
                        .append(item.getName()).append('\n').append(item.getSummary()).append('\n');
                if (!item.getTagList().isEmpty()) out.append("标签：").append(String.join("、", item.getTagList())).append('\n');
                if (item.getSourceUrl() != null) out.append("来源：").append(item.getSource()).append(' ').append(item.getSourceUrl()).append('\n');
                out.append('\n');
            }
        }
        return out.toString();
    }
}
