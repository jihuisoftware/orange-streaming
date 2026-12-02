# Blender 四足角色制作包

在 Orange Streaming 的「角色排练」点击「保存 Blender 制作包」，选择一个父目录。生成的 `studio-fox` 子目录包含可编辑的 `studio-fox.blend`、Blender 已导出的 `studio-fox.glb` 和直播绑定清单 `character.json`。可点击「用 Blender 打开已保存的副本」，或在 Blender 的「文件 → 打开」中选择工程。

## 榛果的骨骼与动作

榛果是 Orange Streaming 的原创示例，允许随项目修改、分发和用于播出。工程包含一套非人形骨架、四条腿、带渐变权重的尾巴、独立下颌、眼部形态键和七种材质。选中骨架，在 Pose Mode 调整关节；在 Action Editor 中切换 `StudioIdle` 和 `Hello` 预览呼吸、摇尾与抬前爪。选择 `FoxSkin` 网格，在 Object Data Properties 的 Shape Keys 中调整 `Blink`。参考相机名为 `StudioCamera`。

| 直播控制 | 本示例的映射 |
|---|---|
| 张口 | 骨骼路径 `StudioFox/Hips/Spine/Chest/Neck/Head/Jaw`，**glTF 局部坐标**旋转轴 `[0.57, 0, -0.82]`，完全张口 34°。 |
| 眨眼 | `StudioFox/FoxSkin` 的位置形态键 `Blink`（索引 0）。 |
| 待机 | 动作 `StudioIdle`，循环播放。 |
| 问候 | 动作 `Hello`，抬前爪、点头并摇尾。 |

## 从 Blender 导出

1. 打开工作副本。保留用于口型的关节、眼部形态键，以及希望播出的动作。修改骨骼的父子关系或名字后，导出的节点路径也可能改变。
2. 在 Blender 中选择 **File → Export → glTF 2.0**，格式选 **glTF Binary (.glb)**。包含网格、形态键、蒙皮和动画。动画模式选 **Actions**，保留需要的待机和问候动作。本示例最多每顶点两个有效骨骼权重，工作台支持每顶点四个。烘焙或采样需要的动作，关闭 Draco、Meshopt 等几何压缩，使用内嵌 PNG/JPEG 或基础色材质。摄影机与灯光只用于美术参考，可在节目导出时关闭。
3. 原绑定保留时，导出为制作包中的 `studio-fox.glb`，调整清单的角色标识或发布版本，再通过 `character.json` 导入。工作台内置的 `studio-fox` 版本 1 供既有房间使用。新模型也可以直接选单个 GLB，在桌面中指定骨骼、形态键、动作、作品名称与使用授权。
4. 在工作台检查中性、完全张口和眨眼问候的试播图。若嘴向侧面转动，请点击「返回调整绑定」修改**局部**轴和角度，再生成试播图。可用「另存已检查的角色包」向同事移交清单和模型，再点击「发布此版本并用于本房间」。直播中的旧场次沿用冻结的角色版本，下一场可以使用新版，也可以恢复上次选角。

## 复验

工程由项目 Rust 工具生成原始蒙皮几何和动作，再在 Blender 5.2.2 LTS 中整理、保存。发行的 GLB 由重新打开该工程后的 Khronos glTF Blender I/O 5.2.40 导出。Blender 编辑与参考渲染在制作时进行，播出使用 Rust 角色工作进程。

```powershell
cargo xtask avatar inspect-glb assets/characters/studio-fox/studio-fox.glb
cargo xtask avatar check assets/characters/studio-fox
cargo xtask avatar render assets/characters/studio-fox 80 target/studio-fox.png
```

也可以从安装目录运行 `orange-streaming.exe --export-blender-kit EXISTING_PARENT`，将相同制作包保存到已有父目录。重复导出会保留已有的同名目录。

自动化往返验收使用 **Khronos 官方发布分支**的原版 `tests/export_gltf.py` 作为 Blender 的测试驱动，文件 SHA-256 为 `f8e0d3fc815ef163388eb33ccaed9b3fbde68e35168c20b5df196710e3eef1c9`。该外部测试工具无需安装到工作台。下例中的最后一个目录由命令新建，保存 Blender 原始渲染、Rust 横竖视图、并排图、日志与 JSON 测量结果。并排图左侧为 Blender，右侧为直播画面。轮廓比较使用 Blender 的透明通道，并在比较前统一平移和等比缩放。[Khronos 5.2 导出测试工具](https://github.com/KhronosGroup/glTF-Blender-IO/blob/7df0ca14ee45f6c22c00cae6595c484af7353889/tests/export_gltf.py)

```powershell
cargo run --release --locked -p xtask -- avatar verify-blender 'C:\Program Files\Blender Foundation\Blender 5.2\blender.exe' '路径\export_gltf.py' 'target\blender-trial'
```

实时机位按节目画幅自动取景。Blender 的 Cycles 参考图包含灯光和色彩管理；工作台支持的材质和实时照明子集见安装目录的角色格式说明。
