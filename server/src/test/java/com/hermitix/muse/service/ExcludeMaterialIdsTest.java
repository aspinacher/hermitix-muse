package com.hermitix.muse.service;

import com.hermitix.muse.MuseH2DataAccess;
import com.hermitix.muse.mapper.MuseMappers;
import com.hermitix.muse.mapper.MuseMaterialMapper;
import com.hermitix.muse.model.MuseDrawRequest;
import com.hermitix.muse.model.MuseDrawResult;
import com.hermitix.muse.model.MuseMaterial;
import com.hermitix.muse.model.MusePreferenceInput;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.time.LocalDateTime;
import java.util.List;
import java.util.Random;
import java.util.Set;
import java.util.UUID;
import java.util.stream.Collectors;

import static org.junit.jupiter.api.Assertions.*;

/**
 * 显式负反馈「换一批／不喜欢」（2026-12-09 第八批）：用户在结果里点名的素材 id 集合，抽卡时从池中移除。
 *
 * 关键性质：**缺省空集 ⇒ 行为与既有完全一致**（故 oracle 向量零影响）。
 * 语义优先级：用户显式否定 **高于** 偏好——即便某素材在白名单里，被排除后也不参与抽卡。
 */
class ExcludeMaterialIdsTest {
    private MuseH2DataAccess data;
    private MuseService service;

    @BeforeEach void setUp() {
        data = MuseH2DataAccess.start();
        data.migrate();
        data.registerMappers(MuseMappers.all());
        service = new MuseService(data, (category, query, limit) -> List.of(), new Random(42));
    }

    @AfterEach void tearDown() {
        service.close();
        data.close();
    }

    private String insertMaterial(String name) {
        return insertMaterial(name, "character");
    }

    private String insertMaterial(String name, String category) {
        MuseMaterial material = new MuseMaterial();
        material.setId(UUID.randomUUID().toString());
        material.setCategory(category);
        material.setName(name);
        material.setSummary("用于验证显式负反馈的素材摘要，长度足够通过描述下限校验。");
        material.setSource("builtin");
        material.setStatus("ENABLED");
        material.setOwnerUserId("");
        material.setCreatedAt(LocalDateTime.now());
        material.setUpdatedAt(LocalDateTime.now());
        data.mapper(MuseMaterialMapper.class).insert(material);
        return material.getId();
    }

    private Set<String> drawnNames(MuseDrawResult result) {
        return result.groups().stream()
                .flatMap(group -> group.items().stream())
                .map(MuseMaterial::getName)
                .collect(Collectors.toSet());
    }

    private MuseDrawRequest request(int count, List<String> exclude) {
        return new MuseDrawRequest(List.of("character"), null, count, "markdown", false, null, 42L, null, null, exclude);
    }

    /** 正例：被点名的素材不再出现。 */
    @Test void excludedMaterialDoesNotAppearInDraw() {
        String unwanted = insertMaterial("不想看到的素材");
        insertMaterial("想要的素材A");
        insertMaterial("想要的素材B");

        MuseDrawResult result = service.draw(request(3, List.of(unwanted)), "local");
        assertFalse(drawnNames(result).contains("不想看到的素材"), "被排除的素材不得出现在结果里");
    }

    /** 正例：缺省（空排除集）行为不变——排除集为空时结果与不带该参数完全一致。 */
    @Test void emptyExcludeSetKeepsExistingBehaviour() {
        insertMaterial("素材A");
        insertMaterial("素材B");
        insertMaterial("素材C");

        MuseDrawResult withEmpty = service.draw(request(3, List.of()), "local");
        MuseDrawResult withoutField = service.draw(
                new MuseDrawRequest(List.of("character"), null, 3, "markdown", false, null, 42L, null, null), "local");
        assertEquals(drawnNames(withoutField), drawnNames(withEmpty), "空排除集与不带该字段的结果必须一致");
        assertEquals(withoutField.content(), withEmpty.content(), "空排除集不得改变输出内容");
    }

    /** 反例：排除不存在的 id 不报错、不改变结果（容错，不让客户端因陈旧 id 失败）。 */
    @Test void excludingUnknownIdIsHarmless() {
        insertMaterial("素材A");
        insertMaterial("素材B");

        MuseDrawResult baseline = service.draw(request(2, List.of()), "local");
        MuseDrawResult withGhost = service.draw(request(2, List.of("不存在的-id")), "local");
        assertEquals(drawnNames(baseline), drawnNames(withGhost), "排除不存在的 id 不得改变结果");
    }

    /**
     * 正例（语义说明）：虚构分类池被排除空后走**既有回退生成**补足（不报错），
     * 且新生成的素材不在排除集里——用户排除的是既有素材，不是「不许再抽这一类」。
     */
    @Test void excludingEverythingInFictionCategoryFallsBackToGeneration() {
        String only = insertMaterial("虚构分类里唯一的素材", "character");
        MuseDrawResult result = service.draw(request(1, List.of(only)), "local");
        assertFalse(drawnNames(result).contains("虚构分类里唯一的素材"),
                "被排除的素材不得出现");
        assertEquals(1, result.groups().size(), "回退生成后仍应产出一组结果");
    }
}
