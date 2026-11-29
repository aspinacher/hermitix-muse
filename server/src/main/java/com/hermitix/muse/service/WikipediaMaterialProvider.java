package com.hermitix.muse.service;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.hermitix.muse.model.MuseCategory;
import com.hermitix.muse.model.MuseMaterial;

import java.net.URI;
import java.net.URLEncoder;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.nio.charset.StandardCharsets;
import java.time.Duration;
import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.CompletionException;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Semaphore;

public final class WikipediaMaterialProvider implements MuseOnlineProvider {
    private static final String CORE_SEARCH = "https://api.wikimedia.org/core/v1/wikipedia/zh/search/page";
    private static final String CORE_PAGE = "https://api.wikimedia.org/core/v1/wikipedia/zh/page/";
    private static final String LEGACY_API = "https://zh.wikipedia.org/w/api.php";
    private static final String DEFAULT_USER_AGENT = "HermitixMuse/0.2 (https://gitee.com/aspinacher/hermitix-muse; creative-writing)";
    private final JsonTransport transport;
    private final ObjectMapper json;
    private final String userAgent;
    private final Semaphore requests;

    @FunctionalInterface
    public interface JsonTransport {
        HttpResult get(String url, String userAgent);
    }
    public record HttpResult(int status, String body, Map<String, List<String>> headers) { }

    public WikipediaMaterialProvider() {
        this(new HttpTransport(HttpClient.newBuilder().connectTimeout(Duration.ofSeconds(4))
                .followRedirects(HttpClient.Redirect.NEVER).build()));
    }
    WikipediaMaterialProvider(JsonTransport transport) {
        this(transport, new ObjectMapper());
    }
    WikipediaMaterialProvider(JsonTransport transport, ObjectMapper json) {
        this.transport = transport;
        this.json = json;
        this.userAgent = System.getenv().getOrDefault("MUSE_WIKIMEDIA_USER_AGENT", DEFAULT_USER_AGENT);
        this.requests = new Semaphore(6, true);
    }

    @Override public List<MuseMaterial> search(MuseCategory category, String query, int limit) {
        String term = category.searchQuery() + (query == null || query.isBlank() ? "" : " " + query.trim());
        int capped = Math.max(1, Math.min(20, limit));
        RuntimeException coreFailure = null;
        try {
            List<Candidate> candidates = parseCandidates(getJson(CORE_SEARCH + "?q=" + encode(term) + "&limit=" + capped));
            List<MuseMaterial> items = fetchFullSummaries(candidates, category);
            if (!items.isEmpty()) return items;
            coreFailure = new IllegalStateException("候选条目没有可用的完整导语");
        } catch (RuntimeException failure) {
            coreFailure = failure;
        }
        try {
            String url = LEGACY_API + "?action=query&format=json&formatversion=2&origin=*&generator=search"
                    + "&gsrsearch=" + encode(term) + "&gsrlimit=" + capped
                    + "&prop=extracts%7Cinfo%7Cpageprops&exintro=true&explaintext=true&exlimit=max&inprop=url";
            return parse(getJson(url), category);
        } catch (RuntimeException legacyFailure) {
            String coreDetail = coreFailure == null ? "未知错误" : String.valueOf(coreFailure.getMessage());
            throw new IllegalStateException("Wikimedia Core API: " + coreDetail
                    + "；MediaWiki API: " + legacyFailure.getMessage(), legacyFailure);
        }
    }

    private List<MuseMaterial> fetchFullSummaries(List<Candidate> candidates, MuseCategory category) {
        if (candidates.isEmpty()) return List.of();
        try (ExecutorService executor = Executors.newVirtualThreadPerTaskExecutor()) {
            List<CompletableFuture<MuseMaterial>> futures = candidates.stream().map(candidate -> CompletableFuture.supplyAsync(
                    () -> fetchSummary(candidate, category), executor)).toList();
            List<MuseMaterial> items = new ArrayList<>();
            for (CompletableFuture<MuseMaterial> future : futures) {
                try {
                    MuseMaterial item = future.join();
                    if (item != null) addIfValid(items, item);
                } catch (CompletionException ignored) {
                    // 单个摘要不可用只跳过该条目；全部不可用时由调用方回退兼容接口。
                }
            }
            return items;
        }
    }

    private MuseMaterial fetchSummary(Candidate candidate, MuseCategory category) {
        JsonNode page;
        try {
            page = json.readTree(getJson(CORE_PAGE + encode(candidate.key()) + "/summary"));
        } catch (Exception failure) {
            return null;
        }
        String type = page.path("type").asText("");
        if ("disambiguation".equals(type)) return null;
        String summary = plain(page.path("extract").asText(""));
        if (summary.isBlank()) summary = plain(page.path("description").asText(""));
        String sourceUrl = page.path("content_urls").path("desktop").path("page").asText(null);
        if (sourceUrl == null) sourceUrl = "https://zh.wikipedia.org/wiki/" + encode(candidate.key()).replace("%2F", "/");
        return material(category, candidate.title(), summary, verifiedUrl(sourceUrl));
    }

    private List<Candidate> parseCandidates(String body) {
        try {
            JsonNode pages = json.readTree(body).path("pages");
            if (!pages.isArray()) return List.of();
            List<Candidate> result = new ArrayList<>();
            for (JsonNode page : pages) {
                String title = page.path("title").asText("").trim();
                String key = page.path("key").asText(title).trim();
                if (title.isBlank() || key.isBlank() || title.contains("消歧义")) continue;
                result.add(new Candidate(title, key));
            }
            return result;
        } catch (Exception failure) {
            throw new IllegalStateException("Wikimedia Core 搜索响应解析失败: " + failure.getMessage(), failure);
        }
    }

    List<MuseMaterial> parse(String body, MuseCategory category) {
        try {
            JsonNode pages = json.readTree(body).path("query").path("pages");
            if (!pages.isArray()) return List.of();
            List<MuseMaterial> items = new ArrayList<>();
            for (JsonNode page : pages) {
                if (page.path("pageprops").has("disambiguation")) continue;
                String name = page.path("title").asText("").trim();
                String summary = plain(page.path("extract").asText(""));
                addIfValid(items, material(category, name, summary, verifiedUrl(page.path("fullurl").asText(null))));
            }
            return items;
        } catch (Exception failure) {
            throw new IllegalStateException("MediaWiki 响应解析失败: " + failure.getMessage(), failure);
        }
    }

    private String getJson(String url) {
        for (int attempt = 0; attempt < 2; attempt++) {
            HttpResult response = getOnce(url);
            if (response.status() == 200) return response.body();
            if ((response.status() == 429 || response.status() == 503) && attempt == 0) {
                sleep(retryDelay(response));
                continue;
            }
            throw new IllegalStateException("HTTP " + response.status());
        }
        throw new IllegalStateException("请求重试后仍失败");
    }

    private HttpResult getOnce(String url) {
        try {
            requests.acquire();
            try {
                return transport.get(url, userAgent);
            } finally {
                requests.release();
            }
        } catch (InterruptedException interrupted) {
            Thread.currentThread().interrupt();
            throw new IllegalStateException("请求已中断", interrupted);
        }
    }

    private static long retryDelay(HttpResult response) {
        String value = response.headers().entrySet().stream().filter(entry -> entry.getKey().equalsIgnoreCase("Retry-After"))
                .flatMap(entry -> entry.getValue().stream()).findFirst().orElse("0");
        try {
            return Math.min(1000L, Math.max(0L, Long.parseLong(value) * 1000L));
        } catch (NumberFormatException ignored) {
            return 250L;
        }
    }
    private static void sleep(long millis) {
        if (millis <= 0) return;
        try {
            Thread.sleep(millis);
        } catch (InterruptedException interrupted) {
            Thread.currentThread().interrupt();
            throw new IllegalStateException("限流重试等待已中断", interrupted);
        }
    }

    private static MuseMaterial material(MuseCategory category, String name, String summary, String sourceUrl) {
        if (summary.length() > 1200) summary = summary.substring(0, 1200) + "…";
        MuseMaterial item = new MuseMaterial();
        item.setId(UUID.nameUUIDFromBytes(("wikipedia:" + category.id() + ":" + name).getBytes(StandardCharsets.UTF_8)).toString());
        item.setCategory(category.id());
        item.setName(name);
        item.setSummary(summary);
        item.setSource("wikipedia");
        item.setSourceUrl(sourceUrl);
        item.setTags("网络," + category.label());
        item.setCreatedAt(LocalDateTime.now());
        item.setOwnerUserId("");
        return item;
    }
    private static void addIfValid(List<MuseMaterial> items, MuseMaterial item) {
        if (item != null && !item.getName().isBlank() && item.getSummary().length() >= 6 && item.getName().length() <= 255) items.add(item);
    }
    private static String verifiedUrl(String value) {
        if (value == null) return null;
        try {
            URI uri = URI.create(value);
            return "https".equals(uri.getScheme()) && "zh.wikipedia.org".equals(uri.getHost()) ? uri.toString() : null;
        } catch (IllegalArgumentException invalid) {
            return null;
        }
    }
    private static String plain(String html) {
        return html.replaceAll("<[^>]*>", "").replace("&amp;", "&").replace("&lt;", "<")
                .replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'")
                .replaceAll("\\[(?:\\d+|citation needed)\\]", "").replaceAll("\\s+", " ").trim();
    }
    private static String encode(String value) { return URLEncoder.encode(value, StandardCharsets.UTF_8).replace("+", "%20"); }

    private record Candidate(String title, String key) { }

    private static final class HttpTransport implements JsonTransport {
        private final HttpClient client;
        private HttpTransport(HttpClient client) { this.client = client; }
        @Override public HttpResult get(String url, String userAgent) {
            HttpRequest request = HttpRequest.newBuilder(URI.create(url)).timeout(Duration.ofSeconds(8))
                    .header("Accept", "application/json").header("User-Agent", userAgent).GET().build();
            try {
                HttpResponse<String> response = client.send(request, HttpResponse.BodyHandlers.limiting(
                        HttpResponse.BodyHandlers.ofString(StandardCharsets.UTF_8), 2_000_000));
                return new HttpResult(response.statusCode(), response.body(), response.headers().map());
            } catch (InterruptedException interrupted) {
                Thread.currentThread().interrupt();
                throw new IllegalStateException("请求已中断", interrupted);
            } catch (java.io.IOException failure) {
                throw new IllegalStateException("网络请求失败: " + failure.getMessage(), failure);
            }
        }
    }
}
