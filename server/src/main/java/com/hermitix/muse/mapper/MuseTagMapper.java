package com.hermitix.muse.mapper;

import com.hermitix.muse.model.MuseTag;
import org.apache.ibatis.annotations.Param;

import java.util.List;

public interface MuseTagMapper {
    /** 标签状态口径常量（数据访问层唯一定义，Service 侧只引用不另写字面量）。 */
    String STATUS_ACTIVE = "ACTIVE";
    String STATUS_MERGED = "MERGED";
    String STATUS_DISABLED = "DISABLED";

    int insert(MuseTag tag);
    MuseTag findById(@Param("id") String id);
    MuseTag findByName(@Param("name") String name);
    List<MuseTag> list(@Param("limit") int limit);
    int updateName(@Param("id") String id, @Param("name") String name);
    int updateStatus(@Param("id") String id, @Param("status") String status, @Param("mergedInto") String mergedInto);
}
