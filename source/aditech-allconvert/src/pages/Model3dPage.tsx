import { Box, Eye, ImageIcon, Loader2 } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import * as THREE from "three";
import { GLTFLoader } from "three/examples/jsm/loaders/GLTFLoader.js";
import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";
import { Button, Card } from "../components/ui";
import { baseName, Check, EngineGate, explain, extOf, FileList, JobResults, Num, Opt, OutputDir, reportQueued, Sel, StartBar, Txt, useApp, useFiles } from "../components/tool";
import { useI18n } from "../i18n";
import { api } from "../services/api";
import type { ModelPreview } from "../types";
import { Stat } from "./ImagePage";

const IN = ["obj", "stl", "ply", "glb", "gltf", "3mf", "fbx", "dae", "blend"];
const OUT = ["glb", "gltf", "obj", "stl", "ply", "3mf", "fbx", "dae", "blend"];
const BLENDER = ["fbx", "dae", "blend"];

export function Model3dPage() {
  const { t } = useI18n();
  const { toast, go } = useApp();
  const f = useFiles();
  const [o, setO] = useState({ format: "glb", scale: 1, center: false, up_axis: "", recompute_normals: false, weld: false, stl_ascii: false, output_dir: "", suffix: "" });
  const set = (p: Partial<typeof o>) => setO((v) => ({ ...v, ...p }));
  const [view, setView] = useState<string | null>(null);
  const needBlender = BLENDER.includes(o.format) || f.files.some((p) => BLENDER.includes(extOf(p)));
  const start = async () => reportQueued(t, toast, await api.convertModels(f.files, o));
  return (
    <div className="space-y-5">
      {needBlender && <EngineGate ids={["blender"]} note="engine.blender_note" />}
      <FileList
        files={f.files}
        onAdd={f.add}
        onRemove={f.remove}
        onClear={f.clear}
        exts={IN}
        folders
        footer={f.files.length > 0 && (
          <div className="mt-3 flex flex-wrap gap-2">
            {f.files.slice(0, 8).map((p) => (
              <Button key={p} variant={view === p ? "gold" : "outline"} className="px-2.5 py-1 text-xs" onClick={() => setView(p)}><Eye size={13} />{baseName(p)}</Button>
            ))}
          </div>
        )}
      />
      {view && <Viewer path={view} onClose={() => setView(null)} />}
      <Card title={t("tool.options")}>
        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 xl:grid-cols-4">
          <Opt label={t("opt.format")}><Sel value={o.format} onChange={(v) => set({ format: v })} options={OUT.map((x) => [x, x.toUpperCase() + (BLENDER.includes(x) ? " (Blender)" : "")] as [string, string])} /></Opt>
          <Opt label={t("m3d.scale")} hint={t("m3d.scale_hint")}><Num value={o.scale} onChange={(v) => set({ scale: v })} min={0} step={0.001} /></Opt>
          <Opt label={t("m3d.up")}><Sel value={o.up_axis} onChange={(v) => set({ up_axis: v })} options={[["", t("m3d.up_keep")], ["y_to_z", "Y-up → Z-up"], ["z_to_y", "Z-up → Y-up"]]} /></Opt>
          <Opt label={t("opt.suffix")}><Txt value={o.suffix} onChange={(v) => set({ suffix: v })} /></Opt>
          <Check value={o.center} onChange={(v) => set({ center: v })} label={t("m3d.center")} />
          <Check value={o.weld} onChange={(v) => set({ weld: v })} label={t("m3d.weld")} />
          <Check value={o.recompute_normals} onChange={(v) => set({ recompute_normals: v })} label={t("m3d.normals")} />
          {o.format === "stl" && <Check value={o.stl_ascii} onChange={(v) => set({ stl_ascii: v })} label={t("m3d.stl_ascii")} />}
          <OutputDir value={o.output_dir} onChange={(v) => set({ output_dir: v })} />
        </div>
      </Card>
      <StartBar count={f.files.length} onStart={start} />
      <JobResults tools={["model3d"]} />
      <Card>
        <div className="flex flex-wrap items-center gap-3 text-sm text-ink-300">
          <ImageIcon size={18} className="text-gold-400" />
          <span className="flex-1">{t("m3d.textures")}</span>
          <Button onClick={() => go("image")}>{t("nav.image")}</Button>
        </div>
      </Card>
    </div>
  );
}

function Viewer({ path, onClose }: { path: string; onClose: () => void }) {
  const { t } = useI18n();
  const host = useRef<HTMLDivElement>(null);
  const [data, setData] = useState<ModelPreview | null>(null);
  const [err, setErr] = useState("");
  const [wire, setWire] = useState(false);
  const wireRef = useRef<(w: boolean) => void>(() => {});

  useEffect(() => {
    setData(null);
    setErr("");
    let alive = true;
    api.previewModel(path).then((d) => alive && setData(d)).catch((e) => alive && setErr(explain(t, String(e)).text));
    return () => { alive = false; };
  }, [path, t]);

  useEffect(() => {
    if (!data || !host.current) return;
    const el = host.current;
    const w = el.clientWidth;
    const h = 420;
    const renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true });
    renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
    renderer.setSize(w, h);
    el.appendChild(renderer.domElement);
    const scene = new THREE.Scene();
    scene.add(new THREE.HemisphereLight(0xffffff, 0x333344, 1.6));
    const sun = new THREE.DirectionalLight(0xffffff, 1.8);
    sun.position.set(3, 5, 4);
    scene.add(sun);
    const camera = new THREE.PerspectiveCamera(45, w / h, 0.001, 1e7);
    const controls = new OrbitControls(camera, renderer.domElement);
    controls.enableDamping = true;
    const bin = Uint8Array.from(atob(data.glb), (c) => c.charCodeAt(0));
    let root: THREE.Object3D | null = null;
    new GLTFLoader().parse(bin.buffer, "", (g) => {
      root = g.scene;
      scene.add(root);
      const box = new THREE.Box3().setFromObject(root);
      const size = box.getSize(new THREE.Vector3()).length() || 1;
      const c = box.getCenter(new THREE.Vector3());
      controls.target.copy(c);
      camera.position.copy(c).add(new THREE.Vector3(size * 0.6, size * 0.45, size * 0.8));
      camera.near = size / 1000;
      camera.far = size * 100;
      camera.updateProjectionMatrix();
      const grid = new THREE.GridHelper(size * 1.5, 20, 0x5b5b66, 0x2a2a33);
      grid.position.set(c.x, box.min.y, c.z);
      scene.add(grid);
    }, (e) => setErr(String(e)));
    wireRef.current = (on) => root?.traverse((o) => {
      const m = (o as THREE.Mesh).material as THREE.MeshStandardMaterial | undefined;
      if (m && "wireframe" in m) m.wireframe = on;
    });
    let raf = 0;
    const loop = () => {
      controls.update();
      renderer.render(scene, camera);
      raf = requestAnimationFrame(loop);
    };
    loop();
    const onResize = () => {
      const nw = el.clientWidth;
      renderer.setSize(nw, h);
      camera.aspect = nw / h;
      camera.updateProjectionMatrix();
    };
    window.addEventListener("resize", onResize);
    return () => {
      cancelAnimationFrame(raf);
      window.removeEventListener("resize", onResize);
      controls.dispose();
      renderer.dispose();
      el.removeChild(renderer.domElement);
    };
  }, [data]);

  useEffect(() => wireRef.current(wire), [wire, data]);
  const i = data?.info;
  return (
    <Card title={<span className="flex items-center gap-2"><Box size={16} />{baseName(path)}</span>} action={<div className="flex gap-1"><Button variant={wire ? "gold" : "ghost"} onClick={() => setWire(!wire)}>{t("m3d.wireframe")}</Button><Button variant="ghost" onClick={onClose}>{t("common.close")}</Button></div>}>
      {err && <div className="rounded-lg bg-red-500/10 px-3 py-2 text-sm text-red-300">{err}</div>}
      {!data && !err && <div className="flex h-40 items-center justify-center text-ink-400"><Loader2 className="animate-spin" /></div>}
      {data && <div ref={host} className="overflow-hidden rounded-xl border border-ink-800 bg-[radial-gradient(circle_at_50%_30%,#22222b,#101015)]" />}
      {i && (
        <div className="mt-3 grid grid-cols-2 gap-2 text-sm sm:grid-cols-3 xl:grid-cols-6">
          <Stat k={t("m3d.meshes")} v={String(i.meshes)} />
          <Stat k={t("m3d.vertices")} v={i.vertices.toLocaleString()} />
          <Stat k={t("m3d.triangles")} v={i.triangles.toLocaleString()} />
          <Stat k={t("m3d.size")} v={i.size.map((v) => +v.toPrecision(4)).join(" × ")} />
          <Stat k={t("m3d.materials")} v={String(i.materials)} />
          <Stat k="UV / N" v={`${i.has_uvs ? "✓" : "✗"} / ${i.has_normals ? "✓" : "✗"}`} />
        </div>
      )}
      <p className="mt-2 text-[11px] text-ink-500">{t("m3d.viewer_hint")}</p>
    </Card>
  );
}
