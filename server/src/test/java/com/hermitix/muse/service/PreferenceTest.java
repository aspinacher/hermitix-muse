package com.hermitix.muse.service;

import com.hermitix.muse.MuseH2DataAccess;
import com.hermitix.muse.mapper.MuseMappers;
import com.hermitix.muse.model.MuseDrawRequest;
import com.hermitix.muse.model.MuseDrawResult;
import com.hermitix.muse.model.MuseMaterial;
import com.hermitix.muse.model.MusePreferenceInput;
import com.hermitix.muse.model.MuseProjectInput;
import com.hermitix.muse.model.MusePurposeInput;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Random;
import java.util.Set;

import static org.junit.jupiter.api.Assertions.*;

/** 抽卡偏好（V9）：校验链 + 白名单/排除/权重池变换 + 加权抽样复现 + 快照留痕 + legacy 全局偏好。 */
class PreferenceTest {
    private MuseH2DataAccess data;
    private MuseService service;
    private String projectId;
    private String purposeId;

    @BeforeEach void setUp() {
        data = MuseH2DataAccess.start();
        data.migrate();
        data.registerMappers(MuseMappers.all());
        service = new MuseService(data, (category, query, limit) -> List.of(), new Random(42));
        projectId = String.valueOf(service.createProject(new MuseProjectInput("偏好测试项目", null), "local").get("id"));
        purposeId = String.valueOf(service.createPurpose(new MusePurposeInput(projectId, "测试目的", null, true,
                termIds("character", 4)), "local").get("id"));
    }
    @AfterEach void tearDown() { service.close(); data.close(); }

    private List<String> termIds(String category, int count) {
        return service.allMaterials(category, "local").stream()
                .filter(item -> "builtin".equals(item.getSource()))
                .limit(count).map(MuseMaterial::getId).toList();
    }

    private MusePreferenceInput.Selector entries(List<String> ids) {
        return new MusePreferenceInput.Selector(ids, null);
    }

    private MusePreferenceInput.Selector tags(List<String> include, List<String> exclude) {
        return new MusePreferenceInput.Selector(null, new MusePreferenceInput.TagRule(include, exclude));
    }

    private Map<String, Object> createWhitelist(List<String> ids) {
        return service.createPreference(new MusePreferenceInput(purposeId, "反派白名单", "category", "character",
                "whitelist", entries(ids), new MusePreferenceInput.Params(true, null, null, null, null),
                true, 0, null), "local");
    }

    @Test void createRejectsInvalidConfiguration() {
        // 选择器为空
        assertThrows(IllegalArgumentException.class, () -> service.createPreference(new MusePreferenceInput(
                purposeId, "空选择器", "category", "character", "whitelist",
                entries(List.of()), null, true, 0, null), "local"));
        // 词条重复
        String id = termIds("character", 1).get(0);
        assertThrows(IllegalArgumentException.class, () -> createWhitelist(List.of(id, id)));
        // 词条不存在
        assertThrows(IllegalArgumentException.class, () -> createWhitelist(List.of("not-exist")));
        // 目的不存在 / 停用 / 归档项目冻结
        assertThrows(IllegalArgumentException.class, () -> service.createPreference(new MusePreferenceInput(
                "missing-purpose", "悬空偏好", "global", null, "weight",
                tags(List.of("标签"), null), new MusePreferenceInput.Params(null, null, 2.0, null, null),
                true, 0, null), "local"));
        // 模式非法
        assertThrows(IllegalArgumentException.class, () -> service.createPreference(new MusePreferenceInput(
                purposeId, "非法模式", "global", null, "boost", entries(List.of(id)), null, true, 0, null), "local"));
        // 权重越界（boost 上限 10.0）
        assertThrows(IllegalArgumentException.class, () -> service.createPreference(new MusePreferenceInput(
                purposeId, "超限权重", "global", null, "weight", entries(List.of(id)),
                new MusePreferenceInput.Params(null, null, 99.0, null, null), true, 0, null), "local"));
        // whitelist 模式携带权重参数
        assertThrows(IllegalArgumentException.class, () -> service.createPreference(new MusePreferenceInput(
                purposeId, "混合参数", "global", null, "whitelist", entries(List.of(id)),
                new MusePreferenceInput.Params(null, null, 2.0, null, null), true, 0, null), "local"));
        // 名称超长
        assertThrows(IllegalArgumentException.class, () -> service.createPreference(new MusePreferenceInput(
                purposeId, "长".repeat(81), "global", null, "weight", entries(List.of(id)),
                new MusePreferenceInput.Params(null, null, 2.0, null, null), true, 0, null), "local"));
        assertTrue(service.preferences("local").isEmpty());
    }

    @Test void preferenceNameIsUniqueWithinScopeAndDuplicateRejected() {
        createWhitelist(termIds("character", 2));
        assertThrows(IllegalArgumentException.class, () -> createWhitelist(termIds("weapon", 2)));
        // 同名但不同 scope 桶允许
        service.createPreference(new MusePreferenceInput(purposeId, "反派白名单", "global", null, "weight",
                entries(termIds("weapon", 1)), new MusePreferenceInput.Params(null, null, 2.0, null, null),
                true, 0, null), "local");
        assertEquals(2, service.preferences("local").size());
    }

    @Test void preferenceCountLimitPerPurpose() {
        data.executeStatement("UPDATE muse_setting SET setting_value = '1' WHERE setting_key = 'preference.max.per.purpose'");
        createWhitelist(termIds("character", 2));
        IllegalArgumentException failure = assertThrows(IllegalArgumentException.class,
                () -> service.createPreference(new MusePreferenceInput(purposeId, "第二条", "global", null, "weight",
                        entries(termIds("weapon", 1)), new MusePreferenceInput.Params(null, null, 2.0, null, null),
                        true, 0, null), "local"));
        assertTrue(failure.getMessage().contains("上限"), failure.getMessage());
    }

    @Test void archivedProjectFreezesPurposePreferences() {
        String id = String.valueOf(createWhitelist(termIds("character", 2)).get("id"));
        service.archiveProject(projectId, "local");
        assertThrows(IllegalArgumentException.class, () -> service.updatePreference(id,
                new MusePreferenceInput(purposeId, "改名", "category", "character", "whitelist",
                        entries(termIds("character", 3)), new MusePreferenceInput.Params(true, null, null, null, null),
                        true, 0, null), "local"));
        assertThrows(IllegalArgumentException.class, () -> service.deletePreference(id, "local"));
        assertThrows(IllegalArgumentException.class, () -> createWhitelist(termIds("character", 3)));
        service.restoreProject(projectId, "local");
        assertNotNull(service.updatePreference(id, new MusePreferenceInput(purposeId, "改名", "category",
                "character", "whitelist", entries(termIds("character", 3)),
                new MusePreferenceInput.Params(true, null, null, null, null), true, 0, null), "local"));
    }

    @Test void whitelistRestrictsPoolAndRejectsInsufficientStrictly() {
        List<String> two = termIds("character", 2);
        String id = String.valueOf(createWhitelist(two).get("id"));
        MuseDrawResult result = service.draw(new MuseDrawRequest(null, null, 2, "json", false, null, 1L, purposeId, null, null), "local");
        Set<String> allowed = new HashSet<>(two);
        for (var group : result.groups()) {
            for (var item : group.items()) assertTrue(allowed.contains(item.getId()),
                    "白名单外词条不得出现: " + item.getId());
        }
        // 命中数与生效记录
        assertEquals(1, result.appliedPreferences().size());
        assertEquals("applied", result.appliedPreferences().get(0).get("effect"));
        assertEquals(2, result.appliedPreferences().get(0).get("matchedCount"));
        // 白名单收窄到 1 条后不足 2 轮 + strict → 400 且指名偏好
        service.updatePreference(id, new MusePreferenceInput(purposeId, "反派白名单", "category", "character",
                "whitelist", entries(List.of(two.get(0))),
                new MusePreferenceInput.Params(true, null, null, null, null), true, 0, null), "local");
        IllegalArgumentException failure = assertThrows(IllegalArgumentException.class,
                () -> service.draw(new MuseDrawRequest(null, null, 2, "json", false, null, 1L, purposeId, null, null), "local"));
        assertTrue(failure.getMessage().contains("反派白名单") && failure.getMessage().contains("不足"), failure.getMessage());
    }

    @Test void nonStrictWhitelistFallsBackWithWarning() {
        String id = termIds("character", 1).get(0);
        service.createPreference(new MusePreferenceInput(purposeId, "宽松白名单", "category", "character",
                "whitelist", entries(List.of(id)), new MusePreferenceInput.Params(false, null, null, null, null),
                true, 0, null), "local");
        MuseDrawResult result = service.draw(new MuseDrawRequest(null, null, 3, "json", false, null, 5L, purposeId, null, null), "local");
        assertEquals(3, result.groups().size());
        assertEquals("ignored", result.appliedPreferences().get(0).get("effect"));
        assertTrue(result.warnings().stream().anyMatch(warning -> warning.contains("宽松白名单")), result.warnings().toString());
    }

    @Test void excludeRemovesEntriesOnLegacyChannel() {
        List<String> excluded = termIds("character", 3);
        service.createPreference(new MusePreferenceInput("*", "排除卡组", "global", null, "exclude",
                entries(excluded), new MusePreferenceInput.Params(true, null, null, null, null), true, 0, null), "local");
        MuseDrawResult result = service.draw(new MuseDrawRequest(List.of("character"), null, 5, "json", false, null, 7L, null, null, null), "local");
        Set<String> banned = new HashSet<>(excluded);
        for (var group : result.groups()) {
            for (var item : group.items()) assertFalse(banned.contains(item.getId()),
                    "被排除词条不得出现: " + item.getId());
        }
        assertEquals("applied", result.appliedPreferences().get(0).get("effect"));
    }

    @Test void weightedDrawIsReproducibleAndStatisticallyBiased() {
        String boosted = termIds("character", 1).get(0);
        service.createPreference(new MusePreferenceInput("*", "主角加权", "global", null, "weight",
                entries(List.of(boosted)), new MusePreferenceInput.Params(null, null, 5.0, 0.2, null), true, 0, null), "local");
        // 同种子可复现
        MuseDrawRequest request = new MuseDrawRequest(List.of("character"), null, 1, "json", false, null, 9L, null, null, null);
        MuseDrawResult first = service.draw(request, "local");
        MuseDrawResult second = service.draw(request, "local");
        assertEquals(first.groups(), second.groups());
        assertEquals(first.catalogFingerprint(), second.catalogFingerprint());
        assertEquals(MuseService.DRAW_ALGORITHM_WEIGHTED, first.algorithm());
        // 加权分布：固定熵源连抽 300 次，boosted 词条出现次数显著高于均匀基线（约 300/池大小）
        int appearances = 0;
        for (int index = 0; index < 300; index++) {
            MuseDrawResult draw = service.draw(new MuseDrawRequest(List.of("character"), null, 1, "json", false, null, null, null, null, null), "local");
            if (boosted.equals(draw.groups().get(0).items().get(0).getId())) appearances++;
        }
        int poolSize = service.allMaterials("character", "local").size();
        assertTrue(appearances > 300 / poolSize * 5,
                "boost=5 应显著提升出现次数: " + appearances + "/" + 300);
        assertTrue(appearances < 300, "加权不等于必中: " + appearances);
    }

    @Test void weightNoOpKeepsUniformPathAndFingerprint() {
        String id = termIds("character", 1).get(0);
        service.createPreference(new MusePreferenceInput("*", "无效权重", "global", null, "weight",
                entries(List.of(id)), new MusePreferenceInput.Params(null, null, 1.0, 1.0, null), true, 0, null), "local");
        MuseDrawResult withPref = service.draw(new MuseDrawRequest(List.of("character"), null, 2, "json", false, null, 11L, null, null, null), "local");
        assertEquals(MuseService.DRAW_ALGORITHM, withPref.algorithm(), "全倍率=1 应回落均匀快路径");
        assertEquals("no-op", withPref.appliedPreferences().get(0).get("effect"));
        assertEquals(List.of(), withPref.warnings());
    }

    @Test void explicitPreferenceIdsNarrowOrReject() {
        String boosted = termIds("character", 1).get(0);
        Map<String, Object> keep = service.createPreference(new MusePreferenceInput("*", "加权A", "global", null,
                "weight", entries(List.of(boosted)), new MusePreferenceInput.Params(null, null, 5.0, 1.0, null),
                true, 0, null), "local");
        service.createPreference(new MusePreferenceInput("*", "排除B", "global", null, "exclude",
                entries(termIds("weapon", 1)), new MusePreferenceInput.Params(true, null, null, null, null),
                true, 0, null), "local");
        // 显式只生效加权A：排除B 不出现于 appliedPreferences
        MuseDrawResult narrowed = service.draw(new MuseDrawRequest(List.of("character"), null, 1, "json", false, null, 13L,
                null, List.of(String.valueOf(keep.get("id"))), null), "local");
        assertEquals(1, narrowed.appliedPreferences().size());
        assertEquals("加权A", narrowed.appliedPreferences().get(0).get("name"));
        // 空列表 = 显式不带任何偏好
        MuseDrawResult none = service.draw(new MuseDrawRequest(List.of("character"), null, 1, "json", false, null, 13L,
                null, List.of(), null), "local");
        assertEquals(MuseService.DRAW_ALGORITHM, none.algorithm());
        assertTrue(none.appliedPreferences().isEmpty());
        // 不存在/不适用 → 400 反枚举
        assertThrows(IllegalArgumentException.class, () -> service.draw(new MuseDrawRequest(
                List.of("character"), null, 1, "json", false, null, 13L, null, List.of("missing-pref"), null), "local"));
    }

    @Test void updateAndDeletePreferenceRoundTrip() {
        String id = String.valueOf(createWhitelist(termIds("character", 2)).get("id"));
        Map<String, Object> updated = service.updatePreference(id, new MusePreferenceInput(purposeId, "改名白名单",
                "category", "character", "whitelist", entries(termIds("character", 3)),
                new MusePreferenceInput.Params(true, "union", null, null, null), false, 3, "备注"), "local");
        assertEquals("改名白名单", updated.get("name"));
        assertEquals(false, updated.get("enabled"));
        assertEquals(3, updated.get("priority"));
        assertEquals("备注", updated.get("note"));
        service.deletePreference(id, "local");
        assertTrue(service.preferences("local").isEmpty());
    }

    @Test void prefSnapshotRecordedInHistory() {
        createWhitelist(termIds("character", 2));
        MuseDrawResult result = service.draw(new MuseDrawRequest(null, null, 2, "json", false, null, 15L, purposeId, null, null), "local");
        Map<String, Object> history = service.historyItem(result.id(), "local");
        @SuppressWarnings("unchecked") Map<String, Object> snapshot = (Map<String, Object>) history.get("prefSnapshot");
        assertNotNull(snapshot, "生效偏好必须写入快照");
        assertEquals(1, ((List<?>) snapshot.get("preferences")).size());
        // 无偏好路径不留快照
        MuseDrawResult plain = service.draw(new MuseDrawRequest(List.of("plant"), null, 1, "json", false, null, 15L, null, null, null), "local");
        assertNull(service.historyItem(plain.id(), "local").get("prefSnapshot"));
    }
}
