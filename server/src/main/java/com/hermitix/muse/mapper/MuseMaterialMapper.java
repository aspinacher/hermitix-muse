package com.hermitix.muse.mapper;

import com.hermitix.muse.model.MuseMaterial;
import org.apache.ibatis.annotations.Param;
import java.util.List;

public interface MuseMaterialMapper {
    int insert(MuseMaterial material);
    MuseMaterial findById(@Param("id") String id);
    MuseMaterial findByCategoryAndName(@Param("category") String category, @Param("name") String name, @Param("ownerUserId") String ownerUserId);
    List<MuseMaterial> listByCategory(@Param("category") String category, @Param("limit") int limit);
    List<MuseMaterial> listAccessible(@Param("category") String category, @Param("userId") String userId, @Param("limit") int limit);
    List<MuseMaterial> listAccessibleAll(@Param("category") String category, @Param("userId") String userId);
    int countByCategory(@Param("category") String category);
    int countAccessible(@Param("category") String category, @Param("userId") String userId);
    int countBuiltin(@Param("category") String category);
    int updateCustom(MuseMaterial material);
    int deleteCustom(@Param("id") String id, @Param("ownerUserId") String ownerUserId);
}
