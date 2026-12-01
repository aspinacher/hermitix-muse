package com.hermitix.muse.mapper;

import com.hermitix.muse.model.MuseMaterial;
import com.hermitix.muse.model.MusePurpose;
import org.apache.ibatis.annotations.Param;

import java.util.List;

public interface MusePurposeMapper {
    int insert(MusePurpose purpose);
    MusePurpose findById(@Param("id") String id, @Param("ownerUserId") String ownerUserId);
    MusePurpose findByName(@Param("name") String name, @Param("projectId") String projectId);
    List<MusePurpose> listByOwner(@Param("ownerUserId") String ownerUserId, @Param("limit") int limit);
    int countByProject(@Param("projectId") String projectId);
    int update(MusePurpose purpose);
    int deleteById(@Param("id") String id, @Param("ownerUserId") String ownerUserId);
    int deleteTerms(@Param("purposeId") String purposeId);
    int insertTerm(@Param("purposeId") String purposeId, @Param("materialId") String materialId, @Param("sortOrder") int sortOrder);
    List<MuseMaterial> listTerms(@Param("purposeId") String purposeId);
    List<String> listTermIds(@Param("purposeId") String purposeId);
}
