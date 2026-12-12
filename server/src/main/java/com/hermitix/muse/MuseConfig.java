package com.hermitix.muse;

import java.net.InetAddress;
import java.util.Map;

public record MuseConfig(String host, int port, String jdbcUrl, String jdbcUser, String jdbcPassword, String apiToken,
                         String webUsername, String webPassword) {
    public static MuseConfig load() { return load(System.getenv()); }
    static MuseConfig load(Map<String, String> env) {
        String host = env.getOrDefault("MUSE_HOST", "127.0.0.1");
        int port = integer(env.get("MUSE_PORT"), 18765);
        if (port < 0 || port > 65535) throw new IllegalArgumentException("MUSE_PORT 必须在 0～65535 之间");
        // H2 2.x 不支持 AUTO_SERVER=TRUE 与 DB_CLOSE_ON_EXIT=FALSE 组合（Feature not supported），
        // 因此文件库默认 URL 只保留 AUTO_SERVER=TRUE 的多进程访问支持。
        String jdbc = env.getOrDefault("MUSE_JDBC_URL", "jdbc:h2:file:./data/muse;MODE=MySQL;AUTO_SERVER=TRUE");
        String user = env.getOrDefault("MUSE_DB_USER", jdbc.startsWith("jdbc:h2:") ? "sa" : "muse");
        String password = env.getOrDefault("MUSE_DB_PASSWORD", "");
        String token = env.getOrDefault("MUSE_API_TOKEN", "muse-dev-token");
        if (token.isBlank()) throw new IllegalArgumentException("MUSE_API_TOKEN 不能为空");
        if (!isLoopback(host) && "muse-dev-token".equals(token)) {
            throw new IllegalArgumentException("监听非本机地址时必须设置独立的 MUSE_API_TOKEN");
        }
        // 网页登录凭据（M2）：只来自环境，无代码默认值（测试值属于部署环境配置，不得写进源码）。
        String webUsername = trimmed(env.get("MUSE_WEB_USERNAME"));
        String webPassword = trimmed(env.get("MUSE_WEB_PASSWORD"));
        if ((webUsername == null) != (webPassword == null)) {
            throw new IllegalArgumentException("MUSE_WEB_USERNAME 与 MUSE_WEB_PASSWORD 必须同时设置");
        }
        return new MuseConfig(host, port, jdbc, user, password, token, webUsername, webPassword);
    }
    private static String trimmed(String value) {
        if (value == null) return null;
        String result = value.trim();
        return result.isEmpty() ? null : result;
    }
    private static int integer(String value, int fallback) {
        if (value == null || value.isBlank()) return fallback;
        try { return Integer.parseInt(value); } catch (NumberFormatException failure) { throw new IllegalArgumentException("MUSE_PORT 必须是整数"); }
    }
    private static boolean isLoopback(String host) {
        if ("localhost".equalsIgnoreCase(host) || "::1".equals(host)) return true;
        try { return InetAddress.getByName(host).isLoopbackAddress(); }
        catch (Exception failure) { return false; }
    }
}
