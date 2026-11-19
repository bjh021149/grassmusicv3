# GrassMusic

基于 [RustMusic](https://github.com/larevuegeek/rustmusic-desktop) 的 Tauri 2 + Svelte 音乐播放器，
在保留其**本地播放**与**本地索引生成**能力的基础上，接入三套后端：

| 后端 | 地址 | 用途 |
|------|------|------|
| Netease Cloud Music API | `http://192.168.1.128:3000` | 搜索、歌单、歌词、每日推荐、播放 URL |
| AList / OpenList | `http://192.168.1.128:5244` | 目录浏览、文件直链、搜索 |
| OpenList 元数据服务 (scraper-api) | `http://127.0.0.1:17800` | 在线元数据/文件版本管理（`/music/meta`、`/music/version`） |

## 目录结构

```
src-tauri/
  src/
    core/audio_player/   # 本地播放引擎（来自参考项目）
    service/library/     # 本地索引：扫描目录 → 提取标签 → 写 SQLite
    musicapi/            # 新增：三个后端客户端 + Tauri commands
      config.rs          #   配置加载（环境变量 / 本地 JSON）
      netease.rs         #   网易云客户端
      alist.rs           #   AList/OpenList 客户端
      metadata.rs        #   元数据服务客户端
      lyric.rs           #   歌词解析（LRC/翻译/YRC逐字/罗马音，移植自 Flutter）
      flow.rs            #   local→cloud 编排：下载→上传 alist→回写 meta/version
      commands.rs        #   暴露给前端的 invoke 命令
    SQL/                 # SQLite 迁移脚本
src/
  lib/services/musicapi/index.ts   # 前端 invoke 封装
  lib/services/...                 # 参考项目原有前端服务
```

## 配置（凭据不进代码库）

复制示例文件并填入真实值（该文件已被 `.gitignore` 忽略，不会提交）：

```bash
cp src-tauri/musicapi.config.example.json src-tauri/musicapi.config.json
```

`src-tauri/musicapi.config.json` 内容示例：

```json
{
  "netease": { "base_url": "http://192.168.1.128:3000", "cookie": "MUSIC_U=...; __csrf=..." },
  "alist":   { "base_url": "http://192.168.1.128:5244", "username": "admin", "password": "..." },
  "metadata":{" base_url": "http://127.0.0.1:17800" },
  "music_root_path": "/nas/音乐"
}
```

也可用环境变量覆盖（优先级高于 JSON），适合不落盘的场景：

```
GM_NETEASE_BASE, GM_NETEASE_COOKIE
GM_ALIST_BASE, GM_ALIST_USER, GM_ALIST_PASS
GM_METADATA_BASE
GM_MUSIC_ROOT    # alist 音乐库根目录，必须以存储名开头（本机 /nas/音乐 可写，默认即此值）
GM_CONFIG_PATH   # 指定另一个配置文件路径
```

## 元数据服务接口（来自服务自带说明）

服务说明：`GET http://127.0.0.1:17800/help/music_meta`、`/help/music_version`。服务监听 `0.0.0.0:17800`，
同网段其它设备把 `127.0.0.1` 换成本机 IP。无需鉴权。

### 写入元数据 — `POST /music/meta`
- 提交：单个对象 / 裸数组 / `{"records":[...]}`，一次最多 200 条。
- 每条必填：`type`（`song`|`singer`|`album`）、`media_id`（64 位小写 hex，客户端生成）、`netease_id`、`name`。
- 可直接贴网易云原话：`id`→netease_id、`ar`→artists、`al`→album、`dt`→时长(ms)、`alia`→aliases。
- ⚠️ 网易云的 `album.type`（"专辑/EP"）与本接口的判别字段 `type` 同名不同义；客户端必须把顶层 `type` 覆写成 `album`，专辑类型放 `album_type`。
- 返回：`{ ok, written, rejected, results[], errors[], seconds }`。逐条校验，坏的不拖累同批其它条。

### 写入文件版本 — `POST /music/version`
- 提交：单个对象 / 裸数组 / `{"versions":[...]}`，一次最多 500 条。
- 每条：`media_id`（64 位小写 hex）、`path`（`/` 开头的 AList 绝对路径），可选 `source_domain`、`version_label`。
- 返回结构同上。

### 查询
- `GET /search?q=&type=song|singer|album&limit=`　`GET /meta/{media_id}`　`GET /versions/{media_id}`　`GET /health`

## 前端调用

```ts
import { musicApi } from '#lib/services/musicapi';

await musicApi.status();                       // 探活三个后端
const r = await musicApi.search('周杰伦', 1);   // 网易云搜索
const mid = await musicApi.newMediaId();       // 64-hex
await musicApi.songToMeta(r.result.songs[0], mid); // 写入元数据索引
const files = await musicApi.alistList('/nas/音乐');   // AList 列目录（路径须以存储名开头）
await musicApi.versionWrite({ versions: [{ media_id: mid, path: '/nas/音乐/周杰伦/歌.flac' }] });
```

### 歌词解析（移植自 grassMusicV2）

`musicApi.lyricParsed(id, durationMs)` 调 `/lyric/new` 并返回结构化四轨歌词，
解析逻辑与 Flutter 逐行对齐（`src-tauri/src/musicapi/lyric.rs`）：

| 字段 | 内容 | 时间格式 |
|---|---|---|
| `lrc` | 普通歌词（剥离 `{...}` 元数据行） | `[mm:ss.xx]` |
| `tlyric` | 翻译 | 同上 |
| `yrc` | 逐字歌词，`words[]` 带每字起止 | `[start,duration]字(start,duration)` |
| `klyric` | 卡拉OK（仅保留 raw） | WAP |
| `romalrc` | 罗马音 | 同 LRC |

每行含 `start_ms` / `end_ms`（末行用 `durationMs` 收尾）/ `text`；同一行多个时间标签
会展开成多行并排序。小数部分按**字面毫秒**解析（与 Flutter 一致：`.630` = 630ms）。

```ts
const ly = await musicApi.lyricParsed('210049', 242000);
ly.lrc.lines[0].text;          // 第一句
ly.yrc.lines[0].words?.[0];    // 第一个字的 start_ms / duration_ms
```

### AList 上传

```ts
// 上传字节到目录（PUT /api/fs/put，File-Path 自动 URL 编码，body 为裸字节流）
await musicApi.alistUpload('/nas/lyrics', 'song.lrc', new Uint8Array(lrcBytes));
// 保存文本（歌词、元数据等）
await musicApi.alistSaveText('song', lrcText, 'lrc', '/nas/lyrics');
```

> 实测端点（2026-11-19）：`PUT /api/fs/put` + `Authorization` + `File-Path`（URL 编码全路径），
> **body 必须是裸字节流**（application/octet-stream）；发 multipart 会把 boundary/请求头一起存进文件。
> 已回读比对内容一致。鉴权 token 登录后内存缓存，登出用 `GET /api/auth/logout`（POST 会落到前端页面，
> 且登出后 token 复问需鉴权端点返回 401）。

### local → cloud 同步流程

职责划分：**openlistmeta（17800）管云端索引**（`/music/meta` + `/music/version`），
**Rust 原有 SQLite（service/library）管本地索引**。`flow` 把一首歌从网易云补齐后同步上云。

```ts
// 单曲：netease 下载 → alist 上传 → 回写 meta/version，返回逐项成功/失败
const r = await musicApi.flowSyncSong('3381542797', 'standard', true);
// 批量：每首独立报告，不互相拖累
const batch = await musicApi.flowSyncSongs(['id1', 'id2'], 'standard', true);
// 确定性 media_id（前端也可自己算）
const mid = await musicApi.flowMediaId('稻香'); // sha256(纯名字) → 64 位小写 hex
```

规则：

| 项 | 规则 |
|---|---|
| media_id | `sha256(name)`，song/album/singer 都用**纯名字**（同名不同类型会共用 id，已接受） |
| 云端目录 | `$music_root_path/$singer/$album/{<song>.<格式>, <song>.lrc, <song>.yrc, <album>.webp}` |
| 音频格式 | 跟随 `song/url/v1` 的 `type` 字段（mp3/flac/m4a/…），**不写死 mp3**；无值时回退 mp3 |
| 封面 | 下载后统一转成 **WebP**（`.webp`）；解码失败才回退原格式 |
| version.path | 音频已上传 → alist 绝对路径；纯 meta（`uploadAssets=false`）→ 用 netease song id |
| version_label | 已上传 → 实际格式大写（如 `FLAC`）；纯 meta → `NETEASE_ID` |
| 写云索引 | song + singer + album 三条 meta（`type` 判别字段顶层覆写，netease 的 `album.type` 改名 `album_type`）；失败逐条进 `errors[]` 不拖累同批 |

`flowSyncSong` 返回的 `local_index` 字段是**与云端同模板**的 meta/version 负载，
供本地 SQLite 索引层持久化（这样本地→云端迁移时 id/path 可直接复用，无需重新抓取）。

> 端到端测试：`cargo test --lib flow::tests::live_sync -- --ignored --nocapture`
> 会真实下载/上传/回写，需三服务在跑。两个坑：
> - Git Bash 下若用 `GM_MUSIC_ROOT=/nas/...` 覆盖，会被 MSYS 路径转换成
>   `C:/.../PortableGit/nas/...`，需加 `MSYS_NO_PATHCONV=1`（直接改 JSON 配置无此问题）。
> - openlistmeta 的 `/music/meta`、`/music/version` **只有 POST、无单条删除接口**，
>   测试写入的记录会留在索引里（本服务基于影子 JSON，删记录需服务端管理操作）；
>   alist 上的测试文件可通过 `/api/fs/remove` 清理。

## 构建

```bash
# 前端
npm install && npm run build

# 后端（构建产物在仓库外：C:/Users/bjh02/AppData/Local/Temp/grassmusic-target）
# 本机必须设 AWS_LC_SYS_NO_ASM=1，否则 aws-lc-sys 编译挂死（原因见下方说明）
cd src-tauri
set AWS_LC_SYS_NO_ASM=1        # PowerShell: $env:AWS_LC_SYS_NO_ASM=1
cargo check --lib
cargo test --lib musicapi
npm run tauri dev
```

> 构建中间产物统一放在仓库外的临时目录（见 `.cargo/config.toml`），
> 验证后按需删除 `C:/Users/bjh02/AppData/Local/Temp/grassmusic-target` 即可，不会污染本仓库。
>
> **为什么必须设 `AWS_LC_SYS_NO_ASM=1`（本机实测结论，2026-11-19）**
>
> - **不是拉不到依赖**：NASM 本机就有（`C:\msys64\usr\bin\nasm.exe`，v2.16.03，只是不在 PATH）；
>   `aws-lc-sys-0.45.0` 源码与预编译 `.obj` 也都在 cargo registry 里，
>   且 `prebuilt-nasm` feature 本来就启用了（`aws-lc-rs` 带入），编译全程不需要联网下载。
> - **真正的卡点**：本机 `cl.exe` 编译 aws-lc 的汇编相关 C 代码时会挂死（CPU 长期为 0）；
>   实测把 msys64 的 NASM 加进 PATH 后依然卡住，所以"补装 NASM"并不能解决。
> - `aws-lc-sys` 不只是 AirPlay 用：`reqwest → rustls`（HTTPS/TLS）同样依赖它，删 AirPlay 也绕不开。
> - 设该变量走纯 C 路径后，`cargo check --lib` 与 `cargo test --lib musicapi` 均实测通过。
>
> 若 `rustc`/`cl.exe` CPU 长时间为 0，多为杀软锁文件导致的瞬断，重跑即可；
> 需要限制并行数用环境变量 `CARGO_BUILD_JOBS=2`（不要把 `-j2` 放在 `--` 之后，那会传给测试程序）。
