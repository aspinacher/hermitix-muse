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
    /** 全量可见池（含停用）：同名查重与管理端「全部」视图使用。 */
    List<MuseMaterial> listAccessibleAll(@Param("category") String category, @Param("userId") String userId);
    /** 启用池：抽卡装载专用，过滤 DISABLED（V12）。 */
    List<MuseMaterial> listAccessibleEnabled(@Param("category") String category, @Param("userId") String userId);
    int countByCategory(@Param("category") String category);
    int countAccessible(@Param("category") String category, @Param("userId") String userId);
    int countBuiltin(@Param("category") String category);
    /** 词条管理分页：category/needle pattern/status 均可为空（null = 不筛）；sort 白名单由调用方校验后传入。 */
    List<MuseMaterial> pageAccessible(@Param("userId") String userId, @Param("category") String category,
                                      @Param("pattern") String pattern, @Param("status") String status,
                                      @Param("sort") String sort, @Param("limit") int limit, @Param("offset") long offset);
    /** 与 pageAccessible 同条件的计数（分页总数）。 */
    long countPageAccessible(@Param("userId") String userId, @Param("category") String category,
                             @Param("pattern") String pattern, @Param("status") String status);
    int updateCustom(MuseMaterial material);
    /** 批量导出（V14）：仅当前 owner 的自定义素材（source='custom'，含停用）；category 可空=全部分类；创建时间升序保证导出稳定。 */
    List<MuseMaterial> listCustomByOwner(@Param("ownerUserId") String ownerUserId, @Param("category") String category);
    /** 状态切换（V12）：对所有可见来源开放（内置 owner='' 或自有自定义）；同步刷新 updated_at。 */
    int updateStatus(@Param("id") String id, @Param("userId") String userId, @Param("status") String status, @Param("updatedAt") java.time.LocalDateTime updatedAt);
    int deleteCustom(@Param("id") String id, @Param("ownerUserId") String ownerUserId);
}