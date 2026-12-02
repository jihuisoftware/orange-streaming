# 角色导入、节目画面和素材授权

## Blender 与通用 GLB

在「角色排练」可直接导入 Blender 导出的 GLB，选择实际节点路径或形态键驱动张口，可选眨眼、待机和问候动作。试播检查通过后可以移交角色包、发布版本或恢复上次选角。内置「榛果」为带下颌、尾巴和四肢骨骼的原创狐狸，工作台可导出含原生 Blender 工程的制作包。通用 GLB 支持顶点法线、蒙皮及形变法线的实时光照，缺少法线的网格使用三角面法线。[制作包和导出步骤](blender-authoring.md)

## VRM 1.0

在「角色排练」选择 VRM 的半身或全身构图，再导入单个 `.vrm`。工作台读取文件内的作者、授权字段、人形骨架及表情，展示中性、张口和眨眼问候三张实际渲染图。确认发布后，模型原件及清单按内容摘要保存。取消导入会放弃这次预览。已发布的旧版本可重新选择，房间也可以恢复上次的角色选择。每场在开播时固定使用的资产；发布新版本后，既有场次重新拉起渲染器时仍加载原版本。

| 部分 | 当前行为 |
|---|---|
| 骨架与姿态 | 按 `humanBones` 中的节点编号识别躯干、头、双臂、手、双腿与脚。校验必需骨骼、节点唯一性、正缩放和主要父子链。由上臂和前臂在初始姿态中的位置计算垂臂姿态；问候驱动头部点头。支持局部旋转复制约束及其权重。 |
| 口型和眨眼 | 音频的开口强度优先驱动 `aa`，依次可用 `oh/ou/ee/ih`，无可用元音形变时可驱动 `jaw`。眨眼使用 `blink` 或分侧的 `blinkLeft/blinkRight`。按绑定权重应用位置形变，支持二值阈值。节目使用语音能量估算开口，不提供逐音素识别。 |
| 画面 | 支持内嵌纹理、基础颜色、透明遮罩、按深度排序的半透明三角形、纹理变换及 unlit 材质。横竖屏分别构图。半身镜头以头部和髋部定位，全身镜头按场景包围范围取景。可选 MToon 材质使用基础色和纹理显示，外观会与美术软件里的描边、阴影有所差异。 |
| 当前边界 | 表情的材质颜色与 UV 动画、注视、弹簧骨、Aim/Roll 约束尚未接入。带未支持的必需扩展，或已选口型/眨眼含未支持的覆盖规则时，导入会报告原因。每包最大 48 MiB，单纹理最大 4096×4096，解码基础色纹理合计上限 16 百万像素（16 Mi）。VRM 0.x 可在制作端转为 1.0 后导入。 |
| 使用条件 | 模型原件及完整内嵌元数据保留在角色包里。工作台列出作者、许可证链接与使用字段。要求署名时，角色画面自带模型名与作者。模型的人格化使用、商用、转发等具体条件以原件和作者许可为准。 |

格式与实现依据见 [VRM 1.0 规范](https://github.com/vrm-c/vrm-specification/tree/master/specification/VRMC_vrm-1.0) 和 [节点约束规范](https://github.com/vrm-c/vrm-specification/tree/master/specification/VRMC_node_constraint-1.0)。

## 安装包内的 Seed-san

**Seed-san model by VirtualCast, Inc.** 模型版权归 VirtualCast, Inc.，适用 VRM Public License 1.0 及文件内的授权设置。原样分发的文件名为 `Seed-san.vrm`。其元数据标注使用者为 `everyone`、商用级别为 `corporation`、允许再分发、署名为 `required`。应用生成的半身构图、点头和口型来自运行时渲染。模型的许可证独立于应用代码。[原作者署名和模型来源](https://github.com/vrm-c/vrm-specification/tree/94e82dd346fa6cf0337c4421728640e5252dd38e/samples/Seed-san) · [VRM Public License 1.0](https://vrm.dev/en/licenses/1.0/index)

发行所用上游提交为 `94e82dd346fa6cf0337c4421728640e5252dd38e`，文件 SHA-256 为 `624d0d554bc205bbdc33e22a68a2c3c20edebb3e573011ead8878a65e5329b23`。卡通鸭和狐狸为本项目原创，使用说明记录于各角色清单。

## Live2D Cubism 和照片级真人的兼容评估

| 来源 | Rust 接入路径与依赖 | 本版验收与发行条件 |
|---|---|---|
| Live2D Cubism | 原生运行时需要 Cubism Core；上游公开的 Framework 与 Core 配套，Core 另随 SDK 获取。可在独立渲染进程通过 Rust FFI 调用 Core，并实现参数映射、遮罩、绘制顺序、动态口型和纹理绘制。现有 PNG 图层角色可直接使用。 | 本版交付 PNG 图层，`.moc3/.model3.json` 暂无原生导入。需有 Core 分发许可、相应模型和纹理的使用权，并按应用类别核对 Live2D 发布许可。获得授权后应在目标 Windows GPU 上验证遮罩、贴图、掉帧与横竖构图。已有演播软件生成的 RTMP 节目可走外部输入。 |
| 照片级真人（以 MuseTalk 为参考） | 上游通过学习模型处理语音和视频中的面部区域。要保持自研代码全 Rust，需在独立进程完成模型转换、特征提取、推理、画面混合和时间戳对齐，或接收制作工具输出的 RTMP。 | 本版内置渲染矩阵为图层、GLB、VRM。上游在 NVIDIA Tesla V100 报告的 30+ fps 是其运行条件下的结果。Rust 后端尚未在本机测得同等性能。纳入发行前需逐项核对权重、上游模型许可、出镜人物及声音授权，验证写实画质、端到端时延、显存和打断时的旧帧清理。 |

上游说明见 [Cubism Native Framework](https://github.com/Live2D/CubismNativeFramework)、[Live2D SDK 发布许可](https://www.live2d.com/en/sdk/license/) 和 [MuseTalk 的运行条件及许可说明](https://github.com/TMElyralab/MuseTalk)。
