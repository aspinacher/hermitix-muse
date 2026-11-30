package com.hermitix.muse.service;

import com.hermitix.muse.model.MuseCategory;
import com.hermitix.muse.model.MuseMaterial;
import org.junit.jupiter.api.Test;

import java.util.List;
import java.util.Map;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.atomic.AtomicReference;

import static org.junit.jupiter.api.Assertions.*;

class WikipediaMaterialProviderTest {
    private static MuseCategory category(String id, String searchQuery) {
        return new MuseCategory(id, id, "测试分类", "✦", searchQuery, 0, true, "real");
    }
    @Test void parsesLegacyFullExtractsAndSkipsDisambiguation() {
        String body = """
                {"query":{"pages":[
                  {"title":"紫禁城","extract":"明清皇宫，位于北京。","fullurl":"https://zh.wikipedia.org/wiki/紫禁城"},
                  {"title":"测试（消歧义）","extract":"多个含义","fullurl":"https://zh.wikipedia.org/wiki/测试","pageprops":{"disambiguation":""}},
                  {"title":"空摘要","extract":"","fullurl":"https://zh.wikipedia.org/wiki/空摘要"},
                  {"title":"含标记","extract":"<b>加粗</b> &amp; 文本","fullurl":"https://zh.wikipedia.org/wiki/含标记"}
                ]}}
                """;
        List<MuseMaterial> items = new WikipediaMaterialProvider().parse(body, category("landmark", "名胜古迹"));
        assertEquals(2, items.size());
        assertEquals("紫禁城", items.get(0).getName());
        assertEquals("加粗 & 文本", items.get(1).getSummary());
    }

    @Test void searchUsesFullSummariesInsteadOfSearchSnippets() {
        AtomicReference<String> userAgent = new AtomicReference<>();
        WikipediaMaterialProvider provider = new WikipediaMaterialProvider((url, agent) -> {
            userAgent.set(agent);
            if (url.contains("search/page")) return ok("""
                    {"pages":[{"key":"银杏","title":"银杏","excerpt":"绝不能使用的搜索碎片"}]}
                    """);
            if (url.contains("/summary")) return ok("""
                    {"title":"银杏","type":"standard","extract":"银杏是原产中国的落叶乔木，扇形叶片在秋季转黄，这一完整导语用于创作素材。",
                     "content_urls":{"desktop":{"page":"https://zh.wikipedia.org/wiki/银杏"}}}
                    """);
            throw new AssertionError("unexpected url " + url);
        });
        List<MuseMaterial> items = provider.search(category("plant", "植物"), "银杏", 1);
        assertEquals(1, items.size());
        assertTrue(items.get(0).getSummary().contains("完整导语"));
        assertFalse(items.get(0).getSummary().contains("搜索碎片"));
        assertTrue(items.get(0).getSourceUrl().startsWith("https://zh.wikipedia.org/"));
        assertTrue(userAgent.get().contains("gitee.com"), "User-Agent 应包含联系页面");
        assertTrue(userAgent.get().contains("hermitix-muse"), "User-Agent 应指向本项目而非其他 Hermitix 项目");
    }

    @Test void fallsBackToLegacyFullExtractSearch() {
        WikipediaMaterialProvider provider = new WikipediaMaterialProvider((url, agent) -> {
            if (url.contains("api.wikimedia.org")) return new WikipediaMaterialProvider.HttpResult(500, "unavailable", Map.of());
            if (url.contains("zh.wikipedia.org/w/api.php")) return ok("""
                    {"query":{"pages":[{"title":"银杏","extract":"这是通过兼容接口取得的完整植物导语，包含形态和分布信息。","fullurl":"https://zh.wikipedia.org/wiki/银杏"}]}}
                    """);
            throw new AssertionError("unexpected url " + url);
        });
        List<MuseMaterial> items = provider.search(category("plant", "植物"), "银杏", 1);
        assertEquals(1, items.size());
        assertTrue(items.get(0).getSummary().contains("完整植物导语"));
    }

    @Test void retriesRateLimitedResponseOnce() {
        AtomicInteger searchCalls = new AtomicInteger();
        WikipediaMaterialProvider provider = new WikipediaMaterialProvider((url, agent) -> {
            if (url.contains("search/page") && searchCalls.incrementAndGet() == 1) {
                return new WikipediaMaterialProvider.HttpResult(429, "slow down", Map.of("Retry-After", List.of("0")));
            }
            if (url.contains("search/page")) return ok("""
                    {"pages":[{"key":"银杏","title":"银杏"}]}
                    """);
            if (url.contains("/summary")) return ok("""
                    {"title":"银杏","type":"standard","extract":"限流重试后取得的完整导语，长度足以作为创作素材使用。"}
                    """);
            throw new AssertionError("unexpected url " + url);
        });
        List<MuseMaterial> items = provider.search(category("plant", "植物"), "银杏", 1);
        assertEquals(1, items.size());
        assertEquals(2, searchCalls.get());
    }

    private static WikipediaMaterialProvider.HttpResult ok(String body) {
        return new WikipediaMaterialProvider.HttpResult(200, body, Map.of());
    }
}
