package com.hermitix.muse.service;

import com.hermitix.muse.MuseH2DataAccess;
import com.hermitix.muse.mapper.MuseMappers;
import com.hermitix.muse.model.MuseDrawRequest;
import com.hermitix.muse.model.MuseDrawResult;
import com.hermitix.muse.model.MuseMaterial;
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

/** 抽卡目的（归属项目）校验链 + 词条组合作为抽卡条件 + 历史快照 + legacy 零退化。 */
class PurposeTest {
    private MuseH2DataAccess data;
    private MuseService service;
    private String projectId;

    @BeforeEach void setUp() {
        data = MuseH2DataAccess.start();
        data.migrate();
        data.registerMappers(MuseMappers.all());
        service = new MuseService(data, (category, query, limit) -> List.of(), new Random(42));
        projectId = String.valueOf(service.createProject(new MuseProjectInput("测试项目", null), "local").get("id"));
    }
    @AfterEach void tearDown() { service.close(); data.close(); }

    private List<String> termIds(String category, int count) {
        return service.allMaterials(category, "local").stream()
                .filter(item -> "builtin".equals(item.getSource()))
                .limit(count).map(MuseMaterial::getId).toList();
    }

    private Map<String, Object> create(String name, List<String> ids) {
        return service.createPurpose(new MusePurposeInput(projectId, name, "测试目的", true, ids), "local");
    }

    @Test void createPurposeRequiresAtLeastOneTerm() {
        assertThrows(IllegalArgumentException.class, () -> create("空组合", List.of()));
        assertThrows(IllegalArgumentException.class, () -> service.createPurpose(
                new MusePurposeInput(projectId, "空组合", null, null, null), "local"));
        assertTrue(service.purposes("local").isEmpty());
    }

    @Test void createPurposeRejectsDuplicateTerms() {
        String id = termIds("character", 1).get(0);
        IllegalArgumentException failure = assertThrows(IllegalArgumentException.class,
                () -> create("重复词条", List.of(id, id)));
        assertTrue(failure.getMessage().contains("重复"), failure.getMessage());
    }

    @Test void createPurposeRejectsUnknownTerm() {
        IllegalArgumentException failure = assertThrows(IllegalArgumentException.class,
                () -> create("未知词条", List.of("not-exist-id")));
        assertTrue(failure.getMessage().contains("不存在"), failure.getMessage());
    }

    @Test void purposeNameIsUniqueWithinProject() {
        create("同一目的", termIds("character", 2));
        IllegalArgumentException failure = assertThrows(IllegalArgumentException.class,
                () -> create("同一目的", termIds("weapon", 2)));
        assertTrue(failure.getMessage().contains("同名"), failure.getMessage());
    }

    @Test void createPurposeRequiresActiveProject() {
        IllegalArgumentException missing = assertThrows(IllegalArgumentException.class,
                () -> service.createPurpose(new MusePurposeInput("missing-project", "目的", null, true,
                        termIds("character", 2)), "local"));
        assertTrue(missing.getMessage().contains("项目不存在"), missing.getMessage());
        service.archiveProject(projectId, "local");
        IllegalArgumentException frozen = assertThrows(IllegalArgumentException.class,
                () -> create("归档项目下建目的", termIds("character", 2)));
        assertTrue(frozen.getMessage().contains("归档"), frozen.getMessage());
    }

    @Test void termCompositionIsTheDrawCondition() {
        List<String> characterTerms = termIds("character", 4);
        List<String> weaponTerms = termIds("weapon", 3);
        List<String> combined = new ArrayList<>(characterTerms);
        combined.addAll(weaponTerms);
        Map<String, Object> purpose = create("反派与兵器", combined);
        String purposeId = String.valueOf(purpose.get("id"));
        assertEquals(projectId, purpose.get("projectId"));
        assertEquals(7, ((List<?>) purpose.get("termIds")).size());

        MuseDrawResult result = service.draw(new MuseDrawRequest(
                null, null, 3, "json", false, null, 20261201L, purposeId, null, null), "local");
        assertEquals(3, result.groups().size());
        Set<String> expected = new HashSet<>(combined);
        for (var group : result.groups()) {
            assertEquals(2, group.items().size(), "每轮从目的涉及的两个分类各抽一张");
            for (var item : group.items()) {
                assertTrue(expected.contains(item.getId()), "结果必须来自目的词条组合: " + item.getId());
            }
        }
        Map<String, Object> history = service.historyItem(result.id(), "local");
        assertEquals(purposeId, history.get("purposeId"));
        @SuppressWarnings("unchecked") Map<String, Object> snapshot = (Map<String, Object>) history.get("purposeSnapshot");
        assertEquals(projectId, snapshot.get("projectId"));
    }

    @Test void purposeAndCategoriesAreMutuallyExclusive() {
        String purposeId = String.valueOf(create("仅人物", termIds("character", 2)).get("id"));
        IllegalArgumentException failure = assertThrows(IllegalArgumentException.class,
                () -> service.draw(new MuseDrawRequest(List.of("weapon"), null, 1, "json", false, null, 1L, purposeId, null, null), "local"));
        assertTrue(failure.getMessage().contains("不能同时"), failure.getMessage());
    }

    @Test void archivedProjectFreezesPurposeDraw() {
        String purposeId = String.valueOf(create("冻结目的", termIds("character", 2)).get("id"));
        service.archiveProject(projectId, "local");
        IllegalArgumentException failure = assertThrows(IllegalArgumentException.class,
                () -> service.draw(new MuseDrawRequest(null, null, 1, "json", false, null, 1L, purposeId, null, null), "local"));
        assertTrue(failure.getMessage().contains("归档"), failure.getMessage());
        service.restoreProject(projectId, "local");
        assertNotNull(service.draw(new MuseDrawRequest(null, null, 1, "json", false, null, 1L, purposeId, null, null), "local"));
    }

    @Test void disabledPurposeCannotDraw() {
        String purposeId = String.valueOf(create("停用目的", termIds("character", 2)).get("id"));
        service.updatePurpose(purposeId, new MusePurposeInput(projectId, "停用目的", null, false, termIds("character", 2)), "local");
        IllegalArgumentException failure = assertThrows(IllegalArgumentException.class,
                () -> service.draw(new MuseDrawRequest(null, null, 1, "json", false, null, 1L, purposeId, null, null), "local"));
        assertTrue(failure.getMessage().contains("停用"), failure.getMessage());
    }

    @Test void purposeCannotChangeProject() {
        String purposeId = String.valueOf(create("归属固定", termIds("character", 2)).get("id"));
        String other = String.valueOf(service.createProject(new MuseProjectInput("另一项目", null), "local").get("id"));
        IllegalArgumentException failure = assertThrows(IllegalArgumentException.class,
                () -> service.updatePurpose(purposeId, new MusePurposeInput(other, "归属固定", null, true, termIds("character", 2)), "local"));
        assertTrue(failure.getMessage().contains("不可变更"), failure.getMessage());
    }

    @Test void updateAndDeletePurpose() {
        String purposeId = String.valueOf(create("可更新目的", termIds("character", 2)).get("id"));
        Map<String, Object> updated = service.updatePurpose(purposeId,
                new MusePurposeInput(projectId, "改名目的", "新说明", true, termIds("weapon", 3)), "local");
        assertEquals("改名目的", updated.get("name"));
        assertEquals(3, ((List<?>) updated.get("termIds")).size());
        service.deletePurpose(purposeId, "local");
        assertTrue(service.purposes("local").isEmpty());
    }

    @Test void legacyDrawKeepsWorkingWithoutPurpose() {
        MuseDrawResult result = service.draw(new MuseDrawRequest(
                List.of("character"), null, 2, "json", false, null, 777L, null, null, null), "local");
        assertEquals(2, result.groups().size());
        assertNull(((Map<?, ?>) service.historyItem(result.id(), "local")).get("purposeId"));
    }
}
