package com.hermitix.muse.mapper;

import org.apache.ibatis.annotations.Param;

import java.util.List;

public interface MuseMaterialTagMapper {
    int insert(@Param("materialId") String materialId, @Param("tagId") String tagId);
    int deleteByMaterialId(@Param("materialId") String materialId);
    /** 按标签 id 集合查关联词条 id（标签筛选的池交集依据）。 */
    List<String> listMaterialIdsByTagIds(@Param("tagIds") List<String> tagIds);
    int countByTag(@Param("tagId") String tagId);
}
