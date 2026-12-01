package com.hermitix.muse.mapper;

import com.hermitix.muse.model.MuseProject;
import org.apache.ibatis.annotations.Param;

import java.util.List;

public interface MuseProjectMapper {
    /** 项目状态口径常量（数据访问层唯一定义，Service 侧只引用不另写字面量）。 */
    String STATUS_ACTIVE = "ACTIVE";
    String STATUS_ARCHIVED = "ARCHIVED";

    int insert(MuseProject project);
    MuseProject findById(@Param("id") String id, @Param("ownerUserId") String ownerUserId);
    MuseProject findByName(@Param("name") String name, @Param("ownerUserId") String ownerUserId);
    List<MuseProject> listByOwner(@Param("ownerUserId") String ownerUserId, @Param("limit") int limit);
    int update(MuseProject project);
    int updateStatus(@Param("id") String id, @Param("ownerUserId") String ownerUserId,
                     @Param("status") String status, @Param("updatedAt") java.time.LocalDateTime updatedAt);
    List<String> listActiveIdsByOwner(@Param("ownerUserId") String ownerUserId);
}
