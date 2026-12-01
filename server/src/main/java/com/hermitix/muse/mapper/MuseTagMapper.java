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

    /** 标签维度字典（V13）：ACTIVE 标签按 dimension 分组计数（dimension='' 不入字典）。 */
    List<DimensionCount> countDimensions();

    /** 维度计数行：dimension → tags；仅 Service 组装 bootstrap tagDimensions 使用。 */
    class DimensionCount {
        private String dimension;
        private long tags;
        public String getDimension() { return dimension; }
        public void setDimension(String value) { dimension = value; }
        public long getTags() { return tags; }
        public void setTags(long value) { tags = value; }
    }
}
