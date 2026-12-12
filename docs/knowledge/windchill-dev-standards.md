# Windchill Java 开发约束（编码规范）

> 适用范围：Windchill 二次开发中写 Java 代码（`ext.*` 业务代码、helper、工具类等）时的硬性约束。
> 本文件可整体拷贝到目标项目作为开发规范；与旧习惯冲突时以本文件为准。
> 条目都是**约束（必须）**，不是建议（可以）。

## 0. 元规则

- **保持严谨，不要猜测；有问题就提出。** 不确定的业务逻辑、API 行为、数据结构，先查证（文档 / 现网 / `wc` 命令）或直接问人，不要猜着写、不要自己臆断。
- **任何原则如果增加了代码复杂度，都要慎重决定。** 规范是指导，不是教条；当某条约束在具体场景会显著增加复杂度时，停下来说明取舍，而不是机械照搬。
- **保持架构和代码简洁；不过度设计、不过度工程化。** 只为当前真实需求做设计，不为想象中的未来抽象；引入框架 / 模式 / 工具类之前先问"没有它是否更简单"。

## 1. 异常处理

1. **不要吃异常。** catch 到异常后不得静默忽略（空 catch、只留注释不处理）；至少记日志并明确处置（补偿、降级、转抛）。
2. **不要无意义地捕获再抛。** 捕获后不做任何实质处理（不补充上下文、不转换业务语义）又原样 throw，是多余代码——直接不捕获，让异常自然上抛。
3. **该抛就抛。** 方法在自己这一层无法妥善处理时，声明抛出（throws 或运行时异常），把决策留给真正能处理的那一层。
4. **事务 / 会话清理用 try/finally，不用 try/catch。** 释放资源、回滚、清理 session 等收尾逻辑放 finally；catch 只留给"确实要处理"的分支。用 try/catch 包事务容易吞掉异常，导致事务状态不可知。
5. **转抛时保留根因。** 确实需要包装（如转成业务异常）时，用 `new XxxException(msg, cause)` 把 cause 传下去，禁止丢失堆栈。

## 2. 注释与文档

1. **每个类和每个 public 方法都必须写 javadoc。** 类注释写清业务职责与设计意图；方法注释写清业务用途、参数、返回值、抛出的异常。关键语义（如"深拷贝"）要写完整方案描述，不要只写"复制"两个字。
2. 注释讲"为什么"和"业务语义"，不重复代码本身已经明说的"怎么做"。

## 3. 结构与简洁

1. **嵌套太深必须用提前返回（guard clause / early return）优化。** 先做前置校验和早退分支，再写主流程，把嵌套深度控制在 3 层以内。
2. **模块高内聚低耦合。** 一个模块 / 类只做一件事；依赖走明确的调用关系，不互相穿插、不共享全局可变状态。
3. **不要补丁式修改，越改越乱。** 发现设计或实现问题就改根源、一次改对；禁止在坏结构上叠补丁（复制一份方法改参数、if 里再套 if 绕过、为兼容旧逻辑加开关）。
4. **修复必须带根因分析和验证。** 修完能说清"为什么这样改"，并用测试类 / 日志确认生效，而不是"先改改看"。

## 4. 日志

1. **多使用 logger。** 关键业务路径、入参出参（脱敏）、分支决策、异常都要记日志，级别恰当（info / debug / warn / error），保证线上能排障。
2. 用项目既有约定的 logger（如 log4j），不要 `System.out`。

## 5. 命名

1. **按业务含义命名，一般不用技术实现含义。** 类、方法、变量名表达"业务上是什么 / 做什么"，不表达"底层怎么实现"。
2. 判断标准：**从调用方视角命名**——名称表达调用方需要知道的契约；实现细节（深拷贝、JSON 序列化、缓存、批量）写进 javadoc，不进主名。
   - 示例：复制 MBOM 零件并深拷贝其子项的方法，业务语义就是"复制 MBOM"，命名为 `copyMBOM(...)`，不叫 `deepCopyMBOM(...)`。
   - 例外：当实现细节是调用方必须区分的行为契约时（如项目里同时存在浅复制和深复制两种方法、调用方要选择），命名必须体现差异（如 `copyMBOM` vs `copyMBOMShallow`），并在 javadoc 说明两者差异。
3. 不用技术栈词当主名：`cloneBean`、`jsonToObj`、`xmlParse` 这类名字只在纯工具类里允许，业务代码一律用业务语义命名。

## 6. Windchill API 常识（禁止多余空校验 / 误判视图）

1. **字符串非空用 Commons `StringUtils`，禁止手写。** Windchill 通常已内置 `org.apache.commons.lang.StringUtils` 或 `org.apache.commons.lang3.StringUtils`；判空 / 判空白一律用 `isBlank` / `isNotBlank` / `isEmpty` / `isNotEmpty` 等封装方法，不要自己写 `== null || "".equals(...)` / `trim().length() == 0`。

```java
// ❌ BAD
if (s == null || s.trim().isEmpty()) { ... }

// ✅ GOOD
if (StringUtils.isBlank(s)) { ... }
```

2. **平台标识 / 状态类 getter 不会返回 null，禁止为此加空校验或三元兜底。** 能调到 `getNumber()` / `getName()` / `getLifeCycleState()` 等时，结果平台保证有值。不要写 `getXxx() == null ? "" : getXxx().toString()`，也不要对结果做 `== null` / `isBlank` 防护。

```java
// ❌ BAD
String state = existing.getLifeCycleState() == null ? ""
        : existing.getLifeCycleState().toString();
String number = part.getNumber() == null ? "" : part.getNumber();

// ✅ GOOD
String state = existing.getLifeCycleState().toString();
String number = part.getNumber();
```

3. **库里查到的 Link，通常不必再判关联端对象是否为 null。** 只要 Link 是从 Persistence / Helper 导航查出来的，RoleA / RoleB（或 Usage 两端）在正常数据下是完整的；不要写「link 非空后再对 `getUses()` / `getUsedBy()` / 另一端对象做 null 防护」这类防御式代码，除非业务上明确要处理脏数据。

4. **带视图 `ConfigSpec` 查 BOM 子件时，会按视图父子关系回退，不要当成“只返回该视图”。** `WTPartHelper.service.getUsesWTPartMasters(..., ConfigSpec)`（以及同类带 ConfigSpec 的取子 API）按视图父子链解析：例如制造视图是设计视图的子视图时，传入制造视图 ConfigSpec，若子件没有制造视图迭代，仍会解析出设计视图迭代。这与标准 PSB / 结构浏览器行为一致——没有制造视图就展示设计视图。业务代码不要据此误判“子件一定有制造视图”，也不要为“查不到同视图就当没有子件”再叠一层手写回退。

5. **集合类型若支持泛型，优先用泛型版本。** 自建或可声明元素类型的集合（`List`/`Set`/`Map`、`ArrayList`、`HashSet`、`HashMap`，以及平台已提供泛型形参的集合 API）必须写清元素类型，禁止无理由使用裸类型（raw type）。平台老 API 本身无泛型（如部分 `QueryResult` / 旧 `WTCollection` 用法）除外，不要为“统一风格”强行包装出无收益的泛型。

```java
// ❌ BAD
List parts = new ArrayList();
Map map = new HashMap();

// ✅ GOOD
List<WTPart> parts = new ArrayList<WTPart>();
Map<String, WTPart> map = new HashMap<String, WTPart>();
```

6. **遍历优先 foreach（增强 for）。** 不需要下标、不需要边遍历边按索引改结构时，用 `for (T item : collection)`，不要写 `for (int i = 0; i < size; i++)`。需要下标、倒序删除、或平台 API 只能按下标取（如部分 `WTList.getPersistable(i)`）时再用索引循环。

```java
// ❌ BAD（无下标需求时）
for (int i = 0; i < parts.size(); i++) {
    WTPart part = parts.get(i);
}

// ✅ GOOD
for (WTPart part : parts) {
    // ...
}
```
