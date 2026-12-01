package com.hermitix.muse.mapper;

import com.hermitix.muse.model.MuseCombo;
import com.hermitix.muse.model.MuseComboSlot;
import org.apache.ibatis.annotations.Param;

import java.util.List;

public interface MuseComboMapper {
    int insert(MuseCombo combo);
    MuseCombo findById(@Param("id") String id, @Param("ownerUserId") String ownerUserId);
    MuseCombo findByName(@Param("name") String name, @Param("ownerUserId") String ownerUserId);
    List<MuseCombo> listByOwner(@Param("ownerUserId") String ownerUserId, @Param("limit") int limit);
    int countByOwner(@Param("ownerUserId") String ownerUserId);
    int update(MuseCombo combo);
    int updateStatus(@Param("id") String id, @Param("ownerUserId") String ownerUserId,
                     @Param("status") String status, @Param("updatedAt") java.time.LocalDateTime updatedAt);
    int deleteById(@Param("id") String id, @Param("ownerUserId") String ownerUserId);

    int deleteSlots(@Param("comboId") String comboId);
    int insertSlot(MuseComboSlot slot);
    List<MuseComboSlot> listSlots(@Param("comboId") String comboId);
}
