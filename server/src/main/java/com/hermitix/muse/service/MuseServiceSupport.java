package com.hermitix.muse.service;

import com.fasterxml.jackson.core.type.TypeReference;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.sql.SQLException;
import java.util.Locale;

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
        // Do not fall back to the exception class name: it is technical noise for the user. The server logs
        // the full exception with the traceId, so the response only needs a readable fallback.
        String message = failure.getMessage() == null ? "未知错误" : failure.getMessage();
        return message.length() > 160 ? message.substring(0, 160) : message;
    }
    /**
     * 唯一键冲突判定（单一真源）：2026-12-09 合并此前散落 5 个类各存一份的同值实现——
     * 同一概念多处存储会让改一处漏其余（口径漂移）。判据：SQLState 23000/23505、
     * MySQL 错误码 1062，或异常链中出现 duplicate entry / duplicate key / unique index 文案。
     */
    static boolean isDuplicateKey(RuntimeException failure) {
        Throwable cursor = failure;
        while (cursor != null) {
            if (cursor instanceof SQLException sql) {
                String state = sql.getSQLState();
                if ("23000".equals(state) || "23505".equals(state) || sql.getErrorCode() == 1062) return true;
            }
            String message = cursor.getMessage() == null ? "" : cursor.getMessage().toLowerCase(Locale.ROOT);
            if (message.contains("duplicate entry") || message.contains("duplicate key") || message.contains("unique index")) return true;
            cursor = cursor.getCause();
        }
        return false;
    }
}
