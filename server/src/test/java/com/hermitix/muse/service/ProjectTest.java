package com.hermitix.muse.service;

import com.hermitix.muse.MuseH2DataAccess;
import com.hermitix.muse.mapper.MuseMappers;
import com.hermitix.muse.model.MuseMaterial;
import com.hermitix.muse.model.MuseProjectInput;
import com.hermitix.muse.model.MusePurposeInput;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.util.List;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.*;

/** 项目归属层领域验收（DOM-01~09 关键用例）。 */
class ProjectTest {
    private MuseH2DataAccess data;
    private MuseService service;

    @BeforeEach void setUp() {
        data = MuseH2DataAccess.start();
        data.migrate();
        data.registerMappers(MuseMappers.all());
        service = new MuseService(data, (category, query, limit) -> List.of(), new java.util.Random(7));
    }
    @AfterEach void tearDown() { service.close(); data.close(); }

    private Map<String, Object> project(String name) {
        return service.createProject(new MuseProjectInput(name, "说明"), "local");
    }

    private List<String> terms() {
        return service.allMaterials("character", "local").stream()
                .filter(item -> "builtin".equals(item.getSource()))
                .limit(2).map(MuseMaterial::getId).toList();
    }

    @Test void dom01PurposeRequiresExistingProject() {
        IllegalArgumentException failure = assertThrows(IllegalArgumentException.class,
                () -> service.createPurpose(new MusePurposeInput("no-project", "目的", null, true, terms()), "local"));
        assertTrue(failure.getMessage().contains("项目不存在"), failure.getMessage());
    }

    @Test void dom02OtherUsersProjectIsNotFound() {
        // 项目属于 other-user；local 用户以此为 projectId 建目的必须按「不存在」拒绝。
        Map<String, Object> foreign = service.createProject(new MuseProjectInput("他人项目", null), "other-user");
        IllegalArgumentException failure = assertThrows(IllegalArgumentException.class,
                () -> service.createPurpose(new MusePurposeInput(String.valueOf(foreign.get("id")), "目的", null, true, terms()), "local"));
        assertTrue(failure.getMessage().contains("项目不存在"), failure.getMessage());
    }

    @Test void dom03ArchivedProjectFreezesEverythingButHistory() {
        Map<String, Object> p = project("可归档项目");
        String id = String.valueOf(p.get("id"));
        Map<String, Object> purpose = service.createPurpose(new MusePurposeInput(id, "目的", null, true, terms()), "local");
        service.archiveProject(id, "local");
        assertThrows(IllegalArgumentException.class, () -> service.createPurpose(
                new MusePurposeInput(id, "新目的", null, true, terms()), "local"));
        assertThrows(IllegalArgumentException.class, () -> service.updatePurpose(
                String.valueOf(purpose.get("id")), new MusePurposeInput(id, "改名", null, true, terms()), "local"));
        assertEquals("ARCHIVED", service.projects("local").stream()
                .filter(item -> id.equals(item.get("id"))).findFirst().orElseThrow().get("status"));
        service.restoreProject(id, "local");
        assertEquals("ACTIVE", service.projects("local").stream()
                .filter(item -> id.equals(item.get("id"))).findFirst().orElseThrow().get("status"));
    }

    @Test void dom04CategoryReuseAcrossPurposesIsFree() {
        Map<String, Object> a = project("项目A");
        Map<String, Object> b = project("项目B");
        assertNotNull(service.createPurpose(new MusePurposeInput(String.valueOf(a.get("id")), "目的A", null, true, terms()), "local"));
        assertNotNull(service.createPurpose(new MusePurposeInput(String.valueOf(b.get("id")), "目的B", null, true, terms()), "local"));
    }

    @Test void dom07DuplicateProjectNameAndPurposeName() {
        project("同名项目");
        assertThrows(IllegalArgumentException.class, () -> project("同名项目"));
        String id = String.valueOf(project("另一个项目").get("id"));
        service.createPurpose(new MusePurposeInput(id, "同名目的", null, true, terms()), "local");
        IllegalArgumentException failure = assertThrows(IllegalArgumentException.class,
                () -> service.createPurpose(new MusePurposeInput(id, "同名目的", null, true, terms()), "local"));
        assertTrue(failure.getMessage().contains("同名"), failure.getMessage());
    }

    @Test void dom09ProjectDeleteIsNotOfferedAndArchiveIsReversible() {
        Map<String, Object> p = project("不删项目");
        String id = String.valueOf(p.get("id"));
        service.archiveProject(id, "local");
        assertEquals(1, service.projects("local").size(), "归档即软删除，项目仍在列表中");
        service.restoreProject(id, "local");
        assertNotNull(service.createPurpose(new MusePurposeInput(id, "恢复后建目的", null, true, terms()), "local"));
    }

    @Test void projectNameAndDescriptionAreValidated() {
        assertThrows(IllegalArgumentException.class, () -> project(" "));
        String longName = "项".repeat(81);
        assertThrows(IllegalArgumentException.class, () -> project(longName));
        Map<String, Object> p = project("正常项目");
        String id = String.valueOf(p.get("id"));
        Map<String, Object> updated = service.updateProject(id, new MuseProjectInput("新名字", "新说明"), "local");
        assertEquals("新名字", updated.get("name"));
        assertEquals(0, ((Number) updated.get("purposeCount")).intValue());
    }
}
