package com.hermitix.muse.service;

import com.hermitix.muse.MuseH2DataAccess;
import com.hermitix.muse.mapper.MuseMappers;
import com.hermitix.muse.model.MuseDrawRequest;
import com.hermitix.muse.model.MuseMaterial;
import com.hermitix.muse.model.MuseMaterialInput;
import com.hermitix.muse.model.MuseMaterialPage;
import com.hermitix.muse.model.MuseMaterialQuery;
import com.hermitix.muse.model.MuseProjectInput;
import com.hermitix.muse.model.MusePurposeInput;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.util.List;
import java.util.Random;

import static org.junit.jupiter.api.Assertions.*;

/**
 * 词条状态（V12）：停用退出抽卡装载池但管理端仍可见（查重/检索）；目的词条同样过滤；
 * 分页查询的筛选/排序/分页参数白名单、状态过滤与 LIKE 字面语义。
 */
class MaterialStatusTest {
    private MuseH2DataAccess data;
    private MuseService service;

    @BeforeEach void setUp() {
        data = MuseH2DataAccess.start();
        data.migrate();
        data.registerMappers(MuseMappers.all());
        service = new MuseService(data, (category, query, limit) -> List.of(), new Random(11));
    }
    @AfterEach void tearDown() { service.close(); data.close(); }

    private MuseMaterial term(String category, String name, String summary) {
        return service.createMaterial(new MuseMaterialInput(category, name, summary, List.of("状态")), "local");
    }

    @Test void disabledTermLeavesDrawPoolButStaysManageable() {
        MuseMaterial created = term("event", "停用事件词条", "这条事件词条用于验证停用后退出抽卡装载池但管理端仍可检索。");
        assertTrue(containsId(service.allMaterials("event", "local"), created.getId()), "全量池初始包含");
        assertTrue(containsId(service.enabledMaterials("event", "local"), created.getId()), "启用池初始包含");
        service.setMaterialStatus(created.getId(), false, "local");
        assertFalse(containsId(service.enabledMaterials("event", "local"), created.getId()), "停用后退出启用池");
        assertTrue(containsId(service.allMaterials("event", "local"), created.getId()), "停用后仍留在全量池（查重/管理视图）");
        // 同态停用幂等（直接返回不写库）；恢复后回到启用池
        service.setMaterialStatus(created.getId(), false, "local");
        service.setMaterialStatus(created.getId(), true, "local");
        assertTrue(containsId(service.enabledMaterials("event", "local"), created.getId()), "恢复后回到启用池");
        assertThrows(IllegalArgumentException.class,
                () -> service.setMaterialStatus("not-exists", false, "local"), "不存在的词条明确拒绝");
    }

    @Test void drawFailsWhenWholeRealCategoryPoolDisabled() {
        // plant 是真实分类：池空时无生成回退，ensurePoolCapacity 直接给出可读失败（ fiction 分类会走生成回退，不适用本断言）。
        List<MuseMaterial> pool = service.allMaterials("plant", "local");
        assertFalse(pool.isEmpty(), "plant 分类应有内置词条");
        for (MuseMaterial item : pool) service.setMaterialStatus(item.getId(), false, "local");
        assertTrue(service.enabledMaterials("plant", "local").isEmpty(), "全部停用后启用池为空");
        IllegalArgumentException failure = assertThrows(IllegalArgumentException.class,
                () -> service.draw(new MuseDrawRequest(List.of("plant"), null, 1, "markdown", false, null, 7L, null, null, null), "local"));
        assertTrue(failure.getMessage().contains("无法无重复抽取"), "停用导致池不足应给出可读原因: " + failure.getMessage());
    }

    @Test void disabledPurposeTermsAreExcludedFromPurposeDraw() {
        MuseMaterial live = term("event", "目的启用词条", "抽卡目的中的启用词条，验证其仍在目的池中参与抽取。");
        MuseMaterial dead = term("event", "目的停用词条", "抽卡目的中的停用词条，验证其被移出目的池。");
        String projectId = service.createProject(new MuseProjectInput("状态测试项目", "验证停用词条对目的抽卡的影响"), "local")
                .get("id").toString();
        service.createPurpose(new MusePurposeInput(projectId, "状态目的", "含停用词条的目的", true, List.of(dead.getId(), live.getId())), "local");
        String purposeId = service.purposes("local").stream()
                .filter(item -> "状态目的".equals(item.get("name"))).findFirst().orElseThrow().get("id").toString();
        MuseDrawRequest request = new MuseDrawRequest(null, null, 1, "json", false, null, 31L, purposeId, null, null);
        service.setMaterialStatus(dead.getId(), false, "local");
        List<String> drawn = service.draw(request, "local").groups().stream()
                .flatMap(group -> group.items().stream()).map(MuseMaterial::getId).toList();
        assertFalse(drawn.contains(dead.getId()), "停用词条不得出现在目的抽卡结果中");
        assertTrue(drawn.contains(live.getId()), "启用词条仍可按目的抽卡");
        // 目的内全部停用时给出专门错误
        service.setMaterialStatus(live.getId(), false, "local");
        IllegalArgumentException failure = assertThrows(IllegalArgumentException.class, () -> service.draw(request, "local"));
        assertTrue(failure.getMessage().contains("均已停用"), "应提示目的词条全部停用: " + failure.getMessage());
    }

    @Test void materialsPageFiltersSortAndPaginates() {
        MuseMaterial alpha = term("event", "分页甲词条", "按名称排序验证分页与关键词筛选的第一条自定义词条。");
        MuseMaterial beta = term("event", "分页乙词条", "按名称排序验证分页与关键词筛选的第二条自定义词条。");
        // 关键词 + 名称升序：两页各 1 条且恰好覆盖两条、不重复（名称升序的具体次序由数据库
        // 中文排序规则决定，H2 二进制序与 MySQL 拼音序不一致，此处只断言分页稳定性）。
        MuseMaterialPage page = service.materialsPage(new MuseMaterialQuery("event", "分页", null, "name", 1, 1), "local");
        assertEquals(1, page.getItems().size());
        assertEquals(2, page.getTotal(), "关键词命中两条自定义词条");
        MuseMaterialPage second = service.materialsPage(new MuseMaterialQuery("event", "分页", null, "name", 2, 1), "local");
        assertEquals(1, second.getItems().size());
        assertEquals(java.util.Set.of(alpha.getId(), beta.getId()),
                java.util.Set.of(page.getItems().get(0).getId(), second.getItems().get(0).getId()),
                "两页恰好覆盖两条自定义词条且不重复");
        // 状态过滤：停用甲后 ENABLED 过滤只剩乙（管理视图全量仍含甲）
        service.setMaterialStatus(alpha.getId(), false, "local");
        MuseMaterialPage enabled = service.materialsPage(new MuseMaterialQuery("event", "分页", "ENABLED", "name", 1, 10), "local");
        assertEquals(1, enabled.getTotal());
        assertEquals(beta.getId(), enabled.getItems().get(0).getId());
        MuseMaterialPage disabled = service.materialsPage(new MuseMaterialQuery("event", "分页", "DISABLED", "name", 1, 10), "local");
        assertEquals(1, disabled.getTotal());
        assertEquals(alpha.getId(), disabled.getItems().get(0).getId());
        // 关键词通配符字面语义：% 不充当通配符
        term("event", "百分号%词条", "验证 LIKE 转义后百分号只按字面命中，不会匹配其它任意文本。");
        MuseMaterialPage literal = service.materialsPage(new MuseMaterialQuery("event", "号%词", null, "name", 1, 10), "local");
        assertEquals(1, literal.getTotal(), "百分号应按字面包含匹配");
        // 越界页不抛错：返回空页；total 仍为全量命中数（分页甲 + 分页乙）
        MuseMaterialPage beyond = service.materialsPage(new MuseMaterialQuery("event", "分页", null, "name", 999, 10), "local");
        assertEquals(0, beyond.getItems().size());
        assertEquals(2, beyond.getTotal());
        // 白名单外的排序/状态明确拒绝
        assertThrows(IllegalArgumentException.class, () -> service.materialsPage(
                new MuseMaterialQuery("event", null, null, "unknown", 1, 10), "local"));
        assertThrows(IllegalArgumentException.class, () -> service.materialsPage(
                new MuseMaterialQuery("event", null, "UNKNOWN", "recent", 1, 10), "local"));
    }

    private static boolean containsId(List<MuseMaterial> pool, String id) {
        return pool.stream().anyMatch(item -> id.equals(item.getId()));
    }
}