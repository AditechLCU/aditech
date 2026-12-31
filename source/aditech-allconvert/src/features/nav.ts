import { Archive, Box, Code2, FileText, Film, FolderCog, History, Image, LayoutDashboard, Music, Settings, type LucideIcon } from "lucide-react";
import type { Key } from "../i18n";

export type PageId = "dashboard" | "image" | "document" | "audio" | "video" | "archive" | "dev" | "model3d" | "files" | "history" | "settings";

export interface NavItem {
  id: PageId;
  icon: LucideIcon;
  label: Key;
  /** development phase that delivers the tool; 0 = available now */
  phase: number;
}

export const NAV: NavItem[] = [
  { id: "dashboard", icon: LayoutDashboard, label: "nav.dashboard", phase: 0 },
  { id: "image", icon: Image, label: "nav.image", phase: 0 },
  { id: "document", icon: FileText, label: "nav.document", phase: 0 },
  { id: "audio", icon: Music, label: "nav.audio", phase: 0 },
  { id: "video", icon: Film, label: "nav.video", phase: 0 },
  { id: "archive", icon: Archive, label: "nav.archive", phase: 0 },
  { id: "dev", icon: Code2, label: "nav.dev", phase: 0 },
  { id: "model3d", icon: Box, label: "nav.model3d", phase: 0 },
  { id: "files", icon: FolderCog, label: "nav.files", phase: 0 },
  { id: "history", icon: History, label: "nav.history", phase: 0 },
  { id: "settings", icon: Settings, label: "nav.settings", phase: 0 },
];
