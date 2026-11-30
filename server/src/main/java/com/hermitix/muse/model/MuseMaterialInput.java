package com.hermitix.muse.model;

import java.util.List;

/**
 * 素材录入请求。档案字段（外貌/性格/背景/能力/习惯/关系）可选：不传视为不更新；
 * 真实类素材语义映射为形态/气质/沿革/用途/时节/关联，虚构类素材原义使用。
 */
public record MuseMaterialInput(String category, String name, String summary, List<String> tags,
                                String appearance, String personality, String background,
                                String abilities, String habits, String relations) {
    public MuseMaterialInput(String category, String name, String summary, List<String> tags) {
        this(category, name, summary, tags, null, null, null, null, null, null);
    }
}