package com.hermitix.muse.service;

import com.hermitix.muse.mapper.MuseProjectMapper;
import com.hermitix.muse.mapper.MusePurposeMapper;
import com.hermitix.muse.model.MuseProject;
import com.hermitix.muse.model.MusePurpose;

/**
 * 工程/目的存在性与归属校验协作者：越权按不存在处理（反枚举）。
 * 2026-12-07 自 MuseService 拆出（规则 22）。供 MusePreferenceAdmin 等协作者复用，
 * 也是后续 MuseProjectAdmin 的种子。
 */
final class MuseProjectGuard {
    private final MuseRepository repository;

    MuseProjectGuard(MuseRepository repository) { this.repository = repository; }

    MuseProject requireProject(String id, String owner) {
        if (id == null || id.isBlank()) throw new IllegalArgumentException("项目 ID 不能为空");
        MuseProject project = repository.mapper(MuseProjectMapper.class).findById(id.trim(), owner);
        if (project == null) throw new IllegalArgumentException("项目不存在或无权访问: " + id);
        return project;
    }

    static void requireActiveProject(MuseProject project, String action) {
        if (!"ACTIVE".equals(project.getStatus())) {
            throw new IllegalArgumentException(action + "：项目「" + project.getName() + "」已归档，先恢复再操作");
        }
    }

    MuseProject requireActiveProject(String projectId, String owner) {
        MuseProject project = requireProject(projectId, owner);
        requireActiveProject(project, "创建或修改抽卡目的");
        return project;
    }

    MusePurpose requirePurpose(String id, String owner) {
        if (id == null || id.isBlank()) throw new IllegalArgumentException("抽卡目的 ID 不能为空");
        MusePurpose purpose = repository.mapper(MusePurposeMapper.class).findById(id.trim(), owner);
        if (purpose == null) throw new IllegalArgumentException("抽卡目的不存在或无权访问: " + id);
        return purpose;
    }
}
