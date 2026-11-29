package com.hermitix.muse.service;

import com.hermitix.muse.model.MuseCategory;
import com.hermitix.muse.model.MuseMaterial;

import java.io.BufferedReader;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.Collections;
import java.util.EnumMap;
import java.util.List;
import java.util.Map;

public final class MuseSeedCatalog {
    private static final Map<MuseCategory, List<MuseMaterial>> SEEDS = load();

    private MuseSeedCatalog() { }
    public static List<MuseMaterial> of(MuseCategory category) { return SEEDS.getOrDefault(category, List.of()); }
    public static int size(MuseCategory category) { return of(category).size(); }

    private static Map<MuseCategory, List<MuseMaterial>> load() {
        Map<MuseCategory, List<MuseMaterial>> result = new EnumMap<>(MuseCategory.class);
        for (MuseCategory category : MuseCategory.values()) result.put(category, new ArrayList<>());
        InputStream input = MuseSeedCatalog.class.getResourceAsStream("/muse-seeds.txt");
        if (input == null) throw new IllegalStateException("缺少内置素材资源 muse-seeds.txt");
        try (BufferedReader reader = new BufferedReader(new InputStreamReader(input, StandardCharsets.UTF_8))) {
            MuseCategory current = null;
            int index = 0;
            String line;
            while ((line = reader.readLine()) != null) {
                line = line.trim();
                if (line.isEmpty()) continue;
                if (line.startsWith("[") && line.endsWith("]")) {
                    String id = line.substring(1, line.length() - 1);
                    current = java.util.Arrays.stream(MuseCategory.values()).filter(c -> c.id().equals(id)).findFirst()
                            .orElseThrow(() -> new IllegalStateException("种子文件未知分类: " + id));
                    index = 0;
                    continue;
                }
                if (current == null) throw new IllegalStateException("种子文件在分类声明前出现素材");
                String[] parts = line.split("\\|", -1);
                if (parts.length != 3 || parts[0].isBlank() || parts[1].isBlank()) {
                    throw new IllegalStateException("种子文件格式错误: " + line);
                }
                MuseMaterial material = new MuseMaterial();
                material.setId("seed-" + current.id() + "-" + (++index));
                material.setCategory(current.id());
                material.setName(parts[0].trim());
                material.setSummary(parts[1].trim());
                material.setTags(parts[2].trim());
                material.setSource("builtin");
                material.setCreatedAt(LocalDateTime.of(2026, 1, 1, 0, 0));
                result.get(current).add(material);
            }
        } catch (java.io.IOException failure) {
            throw new IllegalStateException("读取内置素材失败", failure);
        }
        Map<MuseCategory, List<MuseMaterial>> immutable = new EnumMap<>(MuseCategory.class);
        result.forEach((category, items) -> immutable.put(category, Collections.unmodifiableList(items)));
        return immutable;
    }
}
