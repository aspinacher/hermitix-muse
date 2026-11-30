package com.hermitix.muse.model;

import java.util.List;

/**
 * 素材录入请求。档案字段（外貌/性格/背景/能力/习惯/关系/当前状态）可选：不传视为不更新；
 * 真实类素材语义映射为形态/气质/沿革/用途/时节/关联/现状，虚构类素材原义使用。
 * 约束：性别/生辰八字/星座/爱好/武力值/身高/体型/三围等未提供字段不进入本结构，录入时服务端不代填。
 */
public record MuseMaterialInput(String category, String name, String summary, List<String> tags,
                                String appearance, String personality, String background,
                                String abilities, String habits, String relations, String currentStatus) {
    public MuseMaterialInput(String category, String name, String summary, List<String> tags) {
        this(category, name, summary, tags, null, null, null, null, null, null, null);
    }
}