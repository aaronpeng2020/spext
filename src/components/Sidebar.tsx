import React from "react";
import { useTranslation } from "react-i18next";
import {
  Cog,
  FlaskConical,
  History,
  Info,
  Keyboard,
  Sparkles,
  Cpu,
} from "lucide-react";
import SpextWordmark from "@/spext/SpextWordmark";
import { ModesSettings } from "@/spext/modes/ModesSettings";
import { AsrSettingsPage, AsrSidebarIcon } from "@/spext/asr/AsrSettings";
import {
  LexiconSettingsPage,
  LexiconSidebarIcon,
} from "@/spext/lexicon/LexiconSettings";
import {
  AutocompleteSettingsPage,
  AutocompleteSidebarIcon,
} from "@/spext/autocomplete/AutocompleteSettings";
import { SyncSettingsPage, SyncSidebarIcon } from "@/spext/sync/SyncSettings";
import SpextMark from "@/spext/brand/SpextMark";
import { useEngineSettings } from "@/spext/asr/useGateway";
import { useSettings } from "../hooks/useSettings";
import {
  GeneralSettings,
  AdvancedSettings,
  HistorySettings,
  AboutSettings,
  PostProcessingSettings,
  ModelsSettings,
} from "./settings";

export type SidebarSection = keyof typeof SECTIONS_CONFIG;

interface IconProps {
  width?: number | string;
  height?: number | string;
  size?: number | string;
  className?: string;
  [key: string]: any;
}

interface SectionConfig {
  labelKey: string;
  icon: React.ComponentType<IconProps>;
  /** `null` when App renders the section itself (Debug, with its handlers). */
  component: React.ComponentType | null;
  enabled: (settings: any) => boolean;
}

export const SECTIONS_CONFIG = {
  general: {
    labelKey: "sidebar.general",
    icon: SpextMark,
    component: GeneralSettings,
    enabled: () => true,
  },
  modes: {
    labelKey: "spext.modes.sidebar",
    icon: Keyboard,
    component: ModesSettings,
    enabled: () => true,
  },
  lexicon: {
    labelKey: "spext.lexicon.sidebar",
    icon: LexiconSidebarIcon,
    component: LexiconSettingsPage,
    enabled: () => true,
  },
  autocomplete: {
    labelKey: "spext.autocomplete.sidebar",
    icon: AutocompleteSidebarIcon,
    component: AutocompleteSettingsPage,
    enabled: () => true,
  },
  history: {
    labelKey: "sidebar.history",
    icon: History,
    component: HistorySettings,
    enabled: () => true,
  },
  sync: {
    labelKey: "spext.sync.sidebar",
    icon: SyncSidebarIcon,
    component: SyncSettingsPage,
    enabled: () => true,
  },
  models: {
    labelKey: "sidebar.models",
    icon: Cpu,
    component: ModelsSettings,
    enabled: () => true,
  },
  asr: {
    labelKey: "spext.asr.sidebar",
    icon: AsrSidebarIcon,
    component: AsrSettingsPage,
    enabled: () => true,
  },
  advanced: {
    labelKey: "sidebar.advanced",
    icon: Cog,
    component: AdvancedSettings,
    enabled: () => true,
  },
  postprocessing: {
    labelKey: "sidebar.postProcessing",
    icon: Sparkles,
    component: PostProcessingSettings,
    enabled: (settings) => settings?.post_process_enabled ?? false,
  },
  debug: {
    labelKey: "sidebar.debug",
    icon: FlaskConical,
    component: null,
    enabled: (settings) => settings?.debug_mode ?? false,
  },
  about: {
    labelKey: "sidebar.about",
    icon: Info,
    component: AboutSettings,
    enabled: () => true,
  },
} as const satisfies Record<string, SectionConfig>;

interface SidebarProps {
  activeSection: SidebarSection;
  onSectionChange: (section: SidebarSection) => void;
}

export const Sidebar: React.FC<SidebarProps> = ({
  activeSection,
  onSectionChange,
}) => {
  const { t } = useTranslation();
  const { settings } = useSettings();
  // SPEXT: with a self-hosted service, unused local models and LLMs are hidden
  const { showModels, showLlm } = useEngineSettings();

  const availableSections = Object.entries(SECTIONS_CONFIG)
    .filter(([_, config]) => config.enabled(settings))
    .filter(
      ([id]) =>
        (id !== "models" || showModels) && (id !== "postprocessing" || showLlm),
    )
    .map(([id, config]) => ({ id: id as SidebarSection, ...config }));

  return (
    <div className="flex flex-col w-40 h-full border-e border-line items-center px-2">
      <SpextWordmark width={120} className="m-4" />
      <div className="flex flex-col w-full items-center gap-1 pt-2 border-t border-line">
        {availableSections.map((section) => {
          const Icon = section.icon;
          const isActive = activeSection === section.id;

          return (
            <div
              key={section.id}
              className={`flex gap-2 items-center p-2 w-full rounded-lg cursor-pointer transition-colors ${
                isActive
                  ? "bg-logo-primary/80"
                  : "hover:bg-line hover:opacity-100 opacity-85"
              }`}
              onClick={() => onSectionChange(section.id)}
            >
              <Icon width={24} height={24} className="shrink-0" />
              <p
                className="text-sm font-medium truncate"
                title={t(section.labelKey)}
              >
                {t(section.labelKey)}
              </p>
            </div>
          );
        })}
      </div>
    </div>
  );
};
