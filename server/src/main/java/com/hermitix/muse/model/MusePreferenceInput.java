package com.hermitix.muse.model;

import com.fasterxml.jackson.annotation.JsonInclude;

import java.util.List;

/**
 * 偏好写入载荷。selector 的词条集合 = entryIds ∪ tagRule.include（排除 tagRule.exclude）；
 * params 按 mode 取相关字段：whitelist=strict/combine，exclude=strict，weight=boost/decay/cap。
 * 权重倍率单位为「倍」（1.0 = 不变），存储与阈值侧使用千分比整数，由服务端换算。
 */
public record MusePreferenceInput(String purposeId, String name, String scope, String category, String mode,
                                  Selector selector, Params params, Boolean enabled, Integer priority, String note) {

    @JsonInclude(JsonInclude.Include.NON_NULL)
    public record Selector(List<String> entryIds, TagRule tagRule) { }

    @JsonInclude(JsonInclude.Include.NON_NULL)
    public record TagRule(List<String> include, List<String> exclude) { }

    @JsonInclude(JsonInclude.Include.NON_NULL)
    public record Params(Boolean strict, String combine, Double boost, Double decay, Double cap) { }
}
