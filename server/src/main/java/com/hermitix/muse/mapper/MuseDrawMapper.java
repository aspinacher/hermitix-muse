package com.hermitix.muse.mapper;

import com.hermitix.muse.model.MuseDraw;
import org.apache.ibatis.annotations.Param;
import java.util.List;

public interface MuseDrawMapper {
    int insert(MuseDraw draw);
    List<MuseDraw> listByUser(@Param("userId") String userId, @Param("limit") int limit, @Param("favoriteOnly") boolean favoriteOnly);
    MuseDraw findById(@Param("id") String id, @Param("userId") String userId);
    int updateFavorite(MuseDraw draw);
    int deleteById(@Param("id") String id, @Param("userId") String userId);
}
