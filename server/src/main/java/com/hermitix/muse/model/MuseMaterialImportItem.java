package com.hermitix.muse.model;

import com.fasterxml.jackson.annotation.JsonIgnoreProperties;
import java.util.List;

/**
 * 批量导入单条词条（V14）。业务字段与导出 item 一一对齐（除 id：id 仅存在于导出文件供审计，
 * 导入端不回灌）。档案七字段语义与单条录入一致。服务端 ObjectMapper 开启
 * FAIL_ON_UNKNOWN_PROPERTIES，故显式忽略未知字段以容忍导出文件携带的扩展信息。
 * status 可选：DISABLED=导入后停用（退出抽卡池）；缺省/ENABLED=启用；其余值单条失败。
 */
@JsonIgnoreProperties(ignoreUnknown = true)
public record MuseMaterialImportItem(String category, String name, String summary, List<String> tags,
                                     String appearance, String personality, String background,
                                     String abilities, String habits, String relations, String currentStatus,
                                     String status) {
    /** 复用单条录入校验链（validatedMaterial）的入参视图：去掉 status，档案字段原样透传。 */
    public MuseMaterialInput toInput() {
        return new MuseMaterialInput(category, name, summary, tags, appearance, personality,
                background, abilities, habits, relations, currentStatus);
    }
}
