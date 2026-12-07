package com.hermitix.muse.service;

import com.hermitix.muse.mapper.MuseMaterialMapper;
import com.hermitix.muse.model.MuseCategory;
import com.hermitix.muse.model.MuseMaterial;

import java.sql.SQLException;
import java.time.Duration;
import java.time.Instant;
import java.time.LocalDateTime;
import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.CompletionException;
import java.util.concurrent.ExecutorService;
import java.nio.charset.StandardCharsets;

/**
 * 联网补全协作者：并行抓取 + 缓存写入 + TTL 记忆（refreshTimes）+ 重复键识别。
 * 2026-12-07 自 MuseService 拆出（规则 22）。MuseService 保留 refresh 入口与 HTTP 面委托。
 */
final class MuseRefreshAdmin {
    static final int REFRESH_CACHE_CAP = 256;

    private final MuseRepository repository;
    private final MuseRuntimeCatalog catalog;
    private final MuseOnlineProvider online;
    private final ExecutorService executor;
    private final MuseTagAdmin tagAdmin;
    private final Map<String, Instant> refreshTimes = new LinkedHashMap<>();

    MuseRefreshAdmin(MuseRepository repository, MuseRuntimeCatalog catalog, MuseOnlineProvider online,
            ExecutorService executor, MuseTagAdmin tagAdmin) {
        this.repository = repository;
        this.catalog = catalog;
        this.online = online;
        this.executor = executor;
        this.tagAdmin = tagAdmin;
    }

    private int setting(String key) { return catalog.settingInt(key); }

    record RefreshOutcome(MuseCategory category, int fetched, int stored, String warning) { }

    private static String safeMessage(RuntimeException failure) {
        String message = failure.getMessage() == null ? failure.getClass().getSimpleName() : failure.getMessage();
        return message.length() > 160 ? message.substring(0, 160) : message;
    }

    String normalizeQuery(String query) {
        if (query == null) return "";
        int max = setting("online.query.max.length");
        String clean = query.trim();
        if (clean.length() > max) throw new IllegalArgumentException("联网补全关键词最多 " + max + " 个字符");
        return clean;
    }

    synchronized Map<String, Instant> refreshTimes() { return refreshTimes; }

    List<RefreshOutcome> refreshInParallel(List<MuseCategory> categories, String query, int limit, boolean force) {
        List<CompletableFuture<RefreshOutcome>> futures = categories.stream().map(category -> CompletableFuture.supplyAsync(
                () -> refreshOne(category, query, limit, force), executor)).toList();
        try {
            return futures.stream().map(CompletableFuture::join).toList();
        } catch (CompletionException failure) {
            if (failure.getCause() instanceof RuntimeException runtime) throw runtime;
            throw failure;
        }
    }

    private RefreshOutcome refreshOne(MuseCategory category, String query, int limit, boolean force) {
        String cacheKey = category.id() + "|" + query;
        Instant last = lastRefresh(cacheKey);
        Duration ttl = Duration.ofMinutes(setting("online.cache.ttl.minutes"));
        if (!force && last != null && Duration.between(last, Instant.now()).compareTo(ttl) < 0) {
            return new RefreshOutcome(category, 0, 0, null);
        }
        List<MuseMaterial> fetched;
        try {
            fetched = online.search(category, query, limit);
        } catch (RuntimeException failure) {
            return new RefreshOutcome(category, 0, 0, "「" + category.label() + "」联网补全失败，已使用本地素材：" + safeMessage(failure));
        }
        int stored = 0;
        for (MuseMaterial item : fetched) {
            if (item == null || item.getName() == null || item.getName().isBlank() || item.getSummary() == null || item.getSummary().isBlank()) continue;
            try {
                item.setCategory(category.id());
                item.setName(item.getName().trim());
                if (item.getName().length() > 255) continue;
                if (item.getSource() == null || item.getSource().isBlank()) item.setSource("online");
                if (item.getId() == null || item.getId().isBlank()) {
                    item.setId(UUID.nameUUIDFromBytes((item.getSource() + ":" + category.id() + ":" + item.getName())
                            .getBytes(StandardCharsets.UTF_8)).toString());
                }
                item.setOwnerUserId("");
                item.setCreatedAt(LocalDateTime.now());
                if (repository.mapper(MuseMaterialMapper.class)
                        .findByCategoryAndName(category.id(), item.getName(), "") == null) {
                    stored += repository.mapper(MuseMaterialMapper.class).insert(item);
                    tagAdmin.syncMaterialTags(item.getId(), item.getTags());
                }
            } catch (RuntimeException failure) {
                if (isDuplicateKey(failure)) continue;
                throw new IllegalStateException("素材缓存写入失败（分类「" + category.label() + "」）：" + safeMessage(failure), failure);
            }
        }
        rememberRefresh(cacheKey, Instant.now());
        return new RefreshOutcome(category, fetched.size(), stored, null);
    }

    private Instant lastRefresh(String key) {
        synchronized (refreshTimes) { return refreshTimes.get(key); }
    }
    private void rememberRefresh(String key, Instant when) {
        synchronized (refreshTimes) {
            refreshTimes.put(key, when);
            while (refreshTimes.size() > REFRESH_CACHE_CAP) {
                Iterator<String> eldest = refreshTimes.keySet().iterator();
                eldest.next();
                eldest.remove();
            }
        }
    }

    private static boolean isDuplicateKey(RuntimeException failure) {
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
