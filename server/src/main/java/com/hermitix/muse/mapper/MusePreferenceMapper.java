package com.hermitix.muse.mapper;

import com.hermitix.muse.model.MusePreference;
import org.apache.ibatis.annotations.Param;

import java.util.List;

public interface MusePreferenceMapper {
    int insert(MusePreference preference);
    MusePreference findById(@Param("id") String id, @Param("ownerUserId") String ownerUserId);
    MusePreference findByName(@Param("ownerUserId") String ownerUserId, @Param("purposeId") String purposeId,
                              @Param("scope") String scope, @Param("category") String category, @Param("name") String name);
    List<MusePreference> listByOwner(@Param("ownerUserId") String ownerUserId,
                                     @Param("purposeId") String purposeId, @Param("limit") int limit);
    /** 抽卡装载：owner 下适用指定目的（或全局 *）的全部启用偏好。 */
    List<MusePreference> listEnabledForDraw(@Param("ownerUserId") String ownerUserId, @Param("purposeId") String purposeId);
    int countByPurpose(@Param("ownerUserId") String ownerUserId, @Param("purposeId") String purposeId);
    int update(MusePreference preference);
    int deleteById(@Param("id") String id, @Param("ownerUserId") String ownerUserId);
}
