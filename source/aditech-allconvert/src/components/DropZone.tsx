import { open } from "@tauri-apps/plugin-dialog";
import { FilePlus2, FolderPlus, UploadCloud } from "lucide-react";
import { useI18n } from "../i18n";
import { Button, cx } from "./ui";

/** Visual drop target. The actual drop is caught window-wide in App (Tauri gives real paths). */
export function DropZone({ dragging, onFiles }: { dragging: boolean; onFiles: (paths: string[]) => void }) {
  const { t } = useI18n();
  const pickFiles = async () => {
    const r = await open({ multiple: true, directory: false });
    if (r) onFiles(Array.isArray(r) ? r : [r]);
  };
  const pickFolder = async () => {
    const r = await open({ multiple: false, directory: true });
    if (typeof r === "string") onFiles([r]);
  };
  return (
    <div
      className={cx(
        "relative flex flex-col items-center justify-center rounded-2xl border-2 border-dashed px-6 py-10 text-center transition-colors",
        dragging ? "border-gold-400 bg-gold-500/10" : "border-ink-600 bg-ink-900/60",
      )}
    >
      <div className={cx("mb-3 flex h-14 w-14 items-center justify-center rounded-2xl", dragging ? "bg-gold-500 text-ink-950" : "bg-ink-800 text-gold-400")}>
        <UploadCloud size={28} />
      </div>
      <div className="text-lg font-semibold">{dragging ? t("drop.release") : t("drop.title")}</div>
      <div className="mt-1 max-w-md text-sm text-ink-400">{t("drop.hint")}</div>
      <div className="mt-5 flex gap-2">
        <Button variant="gold" onClick={pickFiles}>
          <FilePlus2 size={16} /> {t("drop.choose_files")}
        </Button>
        <Button onClick={pickFolder}>
          <FolderPlus size={16} /> {t("drop.choose_folder")}
        </Button>
      </div>
      <div className="mt-4 text-[11px] text-ink-600">{t("drop.offline")}</div>
    </div>
  );
}
