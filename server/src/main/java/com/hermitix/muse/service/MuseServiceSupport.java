package com.hermitix.muse.service;

import com.fasterxml.jackson.core.type.TypeReference;
import com.fasterxml.jackson.databind.ObjectMapper;

/**
 * MuseService 通用小工具（JSON 往返/用户归一/异常消息裁剪）：全静态、无状态。
 * 2026-12-07 自 MuseService 拆出（规则 22 收口刀）。协作者类与母文件共用。
 */
final class MuseServiceSupport {
    private MuseServiceSupport() { }

    static <T> T readJson(ObjectMapper json, String value, Class<T> type) {
        try { return json.readValue(value, type); }
        catch (Exception failure) { throw new IllegalStateException("配置 JSON 解析失败", failure); }
    }

    static Object readJson(ObjectMapper json, String value) {
        try { return json.readValue(value, new TypeReference<Object>() { }); }
        catch (Exception failure) { throw new IllegalStateException("配置 JSON 解析失败", failure); }
    }

    static String writeJson(ObjectMapper json, Object value) {
        try { return json.writeValueAsString(value); }
        catch (Exception failure) { throw new IllegalStateException("抽卡历史序列化失败", failure); }
    }

    static String normalizeUser(String userId) {
        if (userId == null || userId.isBlank()) return "local";
        String clean = userId.trim();
        if (clean.length() > 64) throw new IllegalArgumentException("用户 ID 最多 64 个字符");
        return clean;
    }

    static String safeMessage(RuntimeException failure) {
        String message = failure.getMessage() == null ? failure.getClass().getSimpleName() : failure.getMessage();
        return message.length() > 160 ? message.substring(0, 160) : message;
    }
}
