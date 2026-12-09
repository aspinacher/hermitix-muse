package com.hermitix.muse.service;

import com.hermitix.muse.mapper.MuseMaterialMapper;
import com.hermitix.muse.mapper.MuseVocabMapper;
import com.hermitix.muse.model.MuseCategory;
import com.hermitix.muse.model.MuseMaterial;
import com.hermitix.muse.model.MuseVocab;

import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.ThreadLocalRandom;

/**
 * 预埋机制的运行时回退引擎（对应五规则中的「缺失回退」与「版本记录」）：
 * 抽卡时若某虚构分类（content_kind='fiction'）的素材池不足，
 * 用 muse_vocab 词库 + 本地模板组合生成新素材并自动入库（source='generated'，owner='' 全局共享，
 * 带生成批次号 GENERATION_BATCH 以便版本追溯）；生成前按名称回读库内已有素材，命中即复用，保证幂等。
 * 真实分类（real）池不足时抛出可读错误，交调用方提示用户联网补全或由管理员扩充素材。
 * 生成物料与手工/预埋物料过同一套质量闸门（名称、摘要、标签、档案长度）。
 * 「当前状态」（current_status）属于档案七，仅允许用户通过素材库自定义录入；
 * 预埋批次与回退生成一律不得编造（V5 迁移只加列不回填，SeedQualityTest 有守护断言）。
 */
public final class MuseGenerationService {
    /** 生成批次标记：与 LLM 预埋批次（v4-llm-20261130）区分，用于版本记录。 */
    public static final String GENERATION_BATCH = "vocab-fallback-20261130";
    /** 单个素材最多随机组合尝试次数：词库组合空间不足或撞名时给出可读失败，绝不死循环。 */
    static final int MAX_ATTEMPTS = 60;
    /** 档案字段单条上限的设置键（V16）：与 MuseMaterialAdmin 同源（单一事实源，避免两处漂移）。 */
    static final String ARCHIVE_FIELD_MAX_KEY = MuseMaterialAdmin.ARCHIVE_FIELD_MAX_KEY;

    private final MuseRepository repository;
    private final MuseRuntimeCatalog catalog;
    /** 素材落库后的标签同步回调（V11）：生成素材与手写素材过同一套标签结构，由 MuseService 提供实现。 */
    private final java.util.function.Consumer<MuseMaterial> tagSync;

    public MuseGenerationService(MuseRepository repository) {
        this(repository, material -> { });
    }

    public MuseGenerationService(MuseRepository repository, java.util.function.Consumer<MuseMaterial> tagSync) {
        this.repository = repository;
        this.catalog = new MuseRuntimeCatalog(repository);
        this.tagSync = tagSync;
    }

    /**
     * 确保分类素材池不少于 required：不足时按分类属性分流——
     * fiction 回退生成补足（新素材追加进 pool 并落库），real 抛出可读错误。
     * pool 必须已经包含该分类当前全部可见素材（调用方通常来自 allMaterials）。
     */
    public void ensurePoolCapacity(MuseCategory category, List<MuseMaterial> pool, int required) {
        if (pool == null) throw new IllegalArgumentException("素材池引用不能为空");
        if (pool.size() >= required) return;
        if (!category.fiction()) {
            throw new IllegalArgumentException("「" + category.label() + "」是真实素材分类，当前仅有 " + pool.size()
                    + " 条可用素材，无法无重复抽取 " + required + " 轮；请减少抽卡轮数，或由管理员扩充该分类素材");
        }
        Map<String, List<String>> vocab = loadVocab(category.id());
        requireSlots(category, vocab, templateSlots(category.id()));
        MuseMaterialMapper mapper = repository.mapper(MuseMaterialMapper.class);
        Set<String> taken = new HashSet<>();
        for (MuseMaterial item : pool) taken.add(item.getName().toLowerCase(Locale.ROOT));
        int attempts = 0;
        while (pool.size() < required) {
            if (++attempts > MAX_ATTEMPTS) {
                throw new IllegalStateException("分类「" + category.label() + "」的词库组合空间不足，无法回退生成 "
                        + required + " 条互不重复的素材；请扩充 muse_vocab 词库或素材池");
            }
            MuseMaterial material = compose(category.id(), vocab);
            String key = material.getName().toLowerCase(Locale.ROOT);
            if (!taken.add(key)) continue;                          // 与池内既有素材撞名：换一组词
            MuseMaterial existing = mapper.findByCategoryAndName(category.id(), material.getName(), "");
            if (existing != null) {                                  // 幂等回读：库内已有直接复用，不重复写入
                pool.add(existing);
                continue;
            }
            material.setId(UUID.randomUUID().toString());
            material.setSource("generated");
            material.setSeedBatch(GENERATION_BATCH);
            material.setOwnerUserId("");
            LocalDateTime now = LocalDateTime.now();
            material.setCreatedAt(now);
            material.setUpdatedAt(now);
            validate(material);
            try {
                mapper.insert(material);
            } catch (RuntimeException failure) {
                continue;                                            // 并发撞键：换一组词重试（attempts 兜底）
            }
            tagSync.accept(material);
            pool.add(material);
        }
    }

    /** 词库按 slot 聚合；空行与空白行直接跳过（由 requireSlots 报缺）。 */
    private Map<String, List<String>> loadVocab(String categoryId) {
        Map<String, List<String>> vocab = new LinkedHashMap<>();
        for (MuseVocab row : repository.mapper(MuseVocabMapper.class).listEnabledByCategory(categoryId)) {
            if (row.getText() == null || row.getText().isBlank()) continue;
            vocab.computeIfAbsent(row.getSlot(), key -> new ArrayList<>()).add(row.getText().trim());
        }
        return vocab;
    }

    private static void requireSlots(MuseCategory category, Map<String, List<String>> vocab, List<String> slots) {
        for (String slot : slots) {
            List<String> words = vocab.get(slot);
            if (words == null || words.isEmpty()) {
                throw new IllegalStateException("回退词库 muse_vocab 缺少分类「" + category.label()
                        + "」的词位 " + slot + "，无法组合生成素材；请补充词库或由管理员扩充该分类素材");
            }
        }
    }

    /** 每类回退生成模板依赖的词位：与 V4 迁移第 6 节词库一一对应。 */
    static List<String> templateSlots(String categoryId) {
        return switch (categoryId) {
            case "character" -> List.of("surname", "given", "identity", "trait", "goal", "habit", "relation");
            case "weapon" -> List.of("material", "form", "element", "origin", "feature", "deed");
            case "prop" -> List.of("material", "form", "power", "origin", "usage", "owner");
            case "clothing" -> List.of("material", "form", "style", "origin", "function", "occasion");
            case "world" -> List.of("scene", "climate", "rule", "wonder", "cycle", "faction");
            case "faction" -> List.of("name", "emblem", "style", "origin", "power", "rule");
            case "event" -> List.of("scene", "mood", "cause", "effect", "cycle", "legend");
            default -> List.of();
        };
    }

    // ---- 模板组合：每类一套，输出名称/摘要/标签/六档案；模板措辞保证摘要 >= 20 字、档案 >= 10 字 ----

    private static MuseMaterial compose(String categoryId, Map<String, List<String>> vocab) {
        MuseMaterial material = new MuseMaterial();
        material.setCategory(categoryId);
        switch (categoryId) {
            case "character" -> composeCharacter(material, vocab);
            case "weapon" -> composeWeapon(material, vocab);
            case "prop" -> composeProp(material, vocab);
            case "clothing" -> composeClothing(material, vocab);
            case "world" -> composeWorld(material, vocab);
            case "faction" -> composeFaction(material, vocab);
            case "event" -> composeEvent(material, vocab);
            default -> throw new IllegalStateException("分类 " + categoryId + " 未配置回退生成模板");
        }
        return material;
    }

    private static void composeCharacter(MuseMaterial item, Map<String, List<String>> vocab) {
        String surname = pick(vocab, "surname");
        String given = pick(vocab, "given");
        String identity = pick(vocab, "identity");
        String trait = pick(vocab, "trait");
        String goal = pick(vocab, "goal");
        String habit = pick(vocab, "habit");
        String relation = pick(vocab, "relation");
        item.setName(surname + given);
        item.setSummary("一名「" + identity + "」——" + trait + "，毕生夙愿是" + goal + "。");
        item.setTags(String.join(",", List.of(identity, trait, goal)));
        item.setAppearance("辨识度极高的一张脸：身为" + identity + "，" + habit + "的背影最让人过目难忘。");
        item.setPersonality("底色是「" + trait + "」；认定「" + goal + "」之后，九头牛也拉不回他。");
        item.setBackground("来历少有人知：如今以" + identity + "的身份行走四方；旧事都与「" + habit + "」有关。");
        item.setAbilities("立身之本与「" + trait + "」直接相关；外人称它为天赋，他只当作日常。");
        item.setHabits("日常里改不掉的规矩：" + habit + "；每逢大事前三日，必定比平日更谨慎。");
        item.setRelations("关系网简单却有分量：" + relation + "；最信任的人，是把这些看在眼里的老伙计。");
    }

    private static void composeWeapon(MuseMaterial item, Map<String, List<String>> vocab) {
        String material = pick(vocab, "material");
        String form = pick(vocab, "form");
        String element = pick(vocab, "element");
        String origin = pick(vocab, "origin");
        String feature = pick(vocab, "feature");
        String deed = pick(vocab, "deed");
        item.setName(material + form);
        item.setSummary("以" + material + "精心铸成的" + form + "，来历是" + origin + "；" + feature + "。");
        item.setTags(String.join(",", List.of(material, element, form)));
        item.setAppearance("通体以" + material + "锻成的" + form + "；" + origin + "的旧痕留在握柄第三道缠绳处。");
        item.setPersonality("属性近「" + element + "」：不出鞘时沉敛，出鞘后" + feature + "，认主才显锋芒。");
        item.setBackground("来历：" + origin + "；每一道磨损都对应一场" + deed + "。");
        item.setAbilities("实战名头出自「" + deed + "」；特性" + feature + "，从无例外。");
        item.setHabits("养护规矩：每月上油一次，" + feature + "之处最忌潮湿；雨天出鞘后必以干布收刀。");
        item.setRelations("传承方式：" + deed + "由上一任主人亲手相传；如今的故事仍挂在" + origin + "的老伙计嘴边。");
    }

    private static void composeProp(MuseMaterial item, Map<String, List<String>> vocab) {
        String material = pick(vocab, "material");
        String form = pick(vocab, "form");
        String power = pick(vocab, "power");
        String origin = pick(vocab, "origin");
        String usage = pick(vocab, "usage");
        String owner = pick(vocab, "owner");
        item.setName(material + form);
        item.setSummary("一件" + material + "质地的小物件：其实是一具" + form + "，能够" + power + "。");
        item.setTags(String.join(",", List.of(form, power, owner)));
        item.setAppearance("以" + material + "制成的" + form + "，体积不大；" + usage + "的人才能第一眼认出它。");
        item.setPersonality("灵性安静，只在" + usage + "时显灵；对" + power + "从不食言，也从不加价。");
        item.setBackground("出自" + origin + "；辗转多人之手，如今的主人是一名" + owner + "。");
        item.setAbilities("核心异能：" + power + "；传说心无贪念的人才能让它应声而动，贪心者只换来一阵空响。");
        item.setHabits("存放方式：" + usage + "；每逢月晦须取出透气一次，否则灵力大打折扣。");
        item.setRelations("它属于一名" + owner + "，两人相依多年；前任的故事，只在" + origin + "的旧账里查得到。");
    }

    private static void composeClothing(MuseMaterial item, Map<String, List<String>> vocab) {
        String material = pick(vocab, "material");
        String form = pick(vocab, "form");
        String style = pick(vocab, "style");
        String origin = pick(vocab, "origin");
        String function = pick(vocab, "function");
        String occasion = pick(vocab, "occasion");
        item.setName(material + form);
        item.setSummary("以" + material + "裁成的" + form + "，出自" + origin + "，核心功用是" + function + "。");
        item.setTags(String.join(",", List.of(form, style, origin)));
        item.setAppearance(material + "质地的" + form + "，透着" + style + "的气质；" + occasion + "最常穿它出门。");
        item.setPersonality("近于「" + style + "」的气质：平日里不声张，" + occasion + "才值得它郑重出场。");
        item.setBackground("出自" + origin + "；衣衬内里缝着主人手写的小名与入行年份。");
        item.setAbilities("功能取向是" + function + "；针脚里还藏着可拆卸的暗袋，方便收纳急用物件。");
        item.setHabits("养护讲究：" + occasion + "后必定挂起通风；浆洗时严禁揉搓刺绣纹样。");
        item.setRelations("多为" + origin + "中人所穿；行会新成员入会当天，领到的第一件就是它。");
    }

    private static void composeWorld(MuseMaterial item, Map<String, List<String>> vocab) {
        String scene = pick(vocab, "scene");
        String climate = pick(vocab, "climate");
        String rule = pick(vocab, "rule");
        String wonder = pick(vocab, "wonder");
        String cycle = pick(vocab, "cycle");
        String faction = pick(vocab, "faction");
        item.setName(scene + "·" + faction);
        item.setSummary("一片" + scene + "，" + climate + "；此地铁律人人背得：「" + rule + "」。");
        item.setTags(String.join(",", List.of(climate, rule, faction)));
        item.setAppearance("地貌主体是一片" + scene + "，" + climate + "；最负盛名的景观是" + wonder + "，远来者无不驻足。");
        item.setPersonality("此地气场克制而固执，世代遵奉「" + rule + "」；被问及缘由，老人只指向" + wonder + "。");
        item.setBackground("据" + faction + "的档案记载，这里旧貌与今日截然不同；转折点正是" + cycle + "之夜。");
        item.setAbilities("旅人最大的便利来自" + faction + "；" + cycle + "前后还会开放一场以物易物的年市。");
        item.setHabits("节律以" + cycle + "为轴；「" + rule + "」的规矩在节庆日执行得格外严格。");
        item.setRelations("秩序由" + faction + "维系；外来者须先拜会其门，才被允许靠近" + wonder + "。");
    }

    private static void composeFaction(MuseMaterial item, Map<String, List<String>> vocab) {
        String name = pick(vocab, "name");
        String emblem = pick(vocab, "emblem");
        String style = pick(vocab, "style");
        String origin = pick(vocab, "origin");
        String power = pick(vocab, "power");
        String rule = pick(vocab, "rule");
        item.setName(name + "（" + style + "）");
        item.setSummary(origin + "而立的" + name + "，风格" + style + "；看家本领：" + power + "。");
        item.setTags(String.join(",", List.of(name, style, power)));
        item.setAppearance("成员佩" + emblem + "为记，" + style + "的作风从入会第一天就开始打磨。");
        item.setPersonality("整体气质可用「" + style + "」概括；对外第一句总是先递上" + emblem + "的纹样。");
        item.setBackground("成立缘由：" + origin + "；会中长老至今仍能背出最初十条草规。");
        item.setAbilities("安身立命的凭据是" + power + "；别派想学，先过「" + rule + "」这一关。");
        item.setHabits("内部铁律「" + rule + "」无人敢破；每月集会以" + emblem + "点名为始。");
        item.setRelations("渊源最深的是" + origin + "；如今通过" + power + "与全城同行打交道。");
    }

    private static void composeEvent(MuseMaterial item, Map<String, List<String>> vocab) {
        String scene = pick(vocab, "scene");
        String mood = pick(vocab, "mood");
        String cause = pick(vocab, "cause");
        String effect = pick(vocab, "effect");
        String cycle = pick(vocab, "cycle");
        String legend = pick(vocab, "legend");
        item.setName(cause + "之夜（" + mood + "）");
        item.setSummary(cause + "之夜，" + scene + "，" + mood + "满城；直接后果是" + effect + "。");
        item.setTags(String.join(",", List.of(mood, cause, cycle)));
        item.setAppearance("现场是" + scene + "；人群里弥漫着" + mood + "的气息，灯火一直烧到" + effect + "之后。");
        item.setPersonality("整场气质可用「" + mood + "」概括；每个人都在等" + cause + "揭晓答案。");
        item.setBackground("起因要追到" + legend + "；" + cycle + "到来时，旧规矩又被翻了出来。");
        item.setAbilities("直接后果：" + effect + "；城中行会借此重排了" + cycle + "的座次。");
        item.setHabits("固定节律：" + cycle + "；筹备工作从前一季的" + scene + "就开始了。");
        item.setRelations("触动的正是" + effect + "波及的每户人家；老人们至今按" + legend + "教导后人。");
    }

    private static String pick(Map<String, List<String>> vocab, String slot) {
        List<String> words = vocab.get(slot);
        return words.get(ThreadLocalRandom.current().nextInt(words.size()));
    }

    // ---- 质量闸门：与 MuseService.validatedMaterial 同一套规则，生成物料同样必过 ----

    private void validate(MuseMaterial material) {
        MuseCategory category = catalog.category(material.getCategory());
        int nameMax = setting("material.name.max.length");
        int summaryMin = setting("material.summary.min.length");
        int summaryMax = setting("material.summary.max.length");
        int tagsMax = setting("material.tags.max.count");
        int tagMax = setting("material.tag.max.length");
        String name = material.getName() == null ? "" : material.getName().trim();
        String summary = material.getSummary() == null ? "" : material.getSummary().trim();
        if (name.isEmpty() || name.length() > nameMax) {
            throw new IllegalArgumentException("素材名称必须为 1～" + nameMax + " 个字符");
        }
        if (summary.length() < summaryMin || summary.length() > summaryMax) {
            throw new IllegalArgumentException("素材描述必须为 " + summaryMin + "～" + summaryMax + " 个字符");
        }
        List<String> tags = material.getTagList();
        if (tags.size() > tagsMax) throw new IllegalArgumentException("素材标签最多 " + tagsMax + " 个");
        for (String tag : tags) {
            if (tag.isEmpty() || tag.length() > tagMax || tag.contains(",") || tag.contains("\n") || tag.contains("\r")) {
                throw new IllegalArgumentException("每个标签必须为 1～" + tagMax + " 个字符，且不能包含逗号或换行");
            }
        }
        // Arrays.asList 允许 null 元素（List.of 遇 null 抛 NPE）：档案字段整体可空，逐项非空才校验上限。
        // 上限读 muse_setting（V16 单一事实源，与 MuseMaterialAdmin 同键）：改库即时生效。
        int archiveMax = Math.max(1, setting(ARCHIVE_FIELD_MAX_KEY));
        for (String value : java.util.Arrays.asList(material.getAppearance(), material.getPersonality(),
                material.getBackground(), material.getAbilities(), material.getHabits(), material.getRelations(),
                material.getCurrentStatus())) {
            if (value != null && value.length() > archiveMax) {
                throw new IllegalArgumentException("档案字段最多 " + archiveMax + " 个字符");
            }
        }
        material.setName(name);
        material.setSummary(summary);
        material.setCategory(category.id());
    }

    int setting(String key) { return catalog.settingInt(key); }
}