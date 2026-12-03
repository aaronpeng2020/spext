// 模型下载镜像的设置（后端见 src-tauri/src/spext/mirror.rs）。
//
// 中国大陆访问不了 huggingface.co，可以改从 hf-mirror.com 或自己填的镜像下载。
// 默认仍是 Hugging Face 官方地址。
import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands } from "@/bindings";
import { Dropdown } from "@/components/ui/Dropdown";
import { Input } from "@/components/ui/Input";
import { SettingContainer } from "@/components/ui/SettingContainer";

export const HF_MIRROR = "https://hf-mirror.com";

type Choice = "official" | "hfMirror" | "custom";

const choiceOf = (mirror: string | null): Choice =>
  !mirror ? "official" : mirror === HF_MIRROR ? "hfMirror" : "custom";

/** 当前镜像（null 是官方地址）和保存函数；保存失败返回错误信息。 */
const useModelMirror = () => {
  const [mirror, setMirror] = useState<string | null>(null);
  const [loaded, setLoaded] = useState(false);
  useEffect(() => {
    commands
      .getModelMirror()
      .then(setMirror)
      .catch(() => setMirror(null))
      .finally(() => setLoaded(true));
  }, []);
  const save = async (next: string | null): Promise<string | null> => {
    const result = await commands.setModelMirror(next);
    if (result.status === "error") return result.error;
    setMirror(result.data);
    return null;
  };
  return { mirror, loaded, save };
};

interface ModelMirrorSettingProps {
  descriptionMode?: "inline" | "tooltip";
  grouped?: boolean;
}

/** 设置页里的一项：下载来源下拉框，选「自定义」时填地址。 */
export const ModelMirrorSetting: React.FC<ModelMirrorSettingProps> = ({
  descriptionMode = "tooltip",
  grouped = false,
}) => {
  const { t } = useTranslation();
  const { mirror, loaded, save } = useModelMirror();
  const [custom, setCustom] = useState(false);
  const [draft, setDraft] = useState("");
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!loaded) return;
    setCustom(choiceOf(mirror) === "custom");
    if (choiceOf(mirror) === "custom") setDraft(mirror ?? "");
  }, [loaded, mirror]);

  const choice: Choice = custom ? "custom" : choiceOf(mirror);
  const options = [
    { value: "official", label: t("spext.modelMirror.options.official") },
    { value: "hfMirror", label: t("spext.modelMirror.options.hfMirror") },
    { value: "custom", label: t("spext.modelMirror.options.custom") },
  ];

  const apply = async (next: string | null) => {
    const failed = await save(next);
    setError(failed ? t("spext.modelMirror.invalid") : null);
  };

  const onSelect = (value: string) => {
    setError(null);
    if (value === "custom") {
      setCustom(true);
      setDraft(mirror && mirror !== HF_MIRROR ? mirror : "");
      return;
    }
    setCustom(false);
    void apply(value === "hfMirror" ? HF_MIRROR : null);
  };

  return (
    <SettingContainer
      title={t("spext.modelMirror.title")}
      description={t("spext.modelMirror.description")}
      descriptionMode={descriptionMode}
      grouped={grouped}
    >
      <div className="flex flex-col items-end gap-1">
        <Dropdown
          options={options}
          selectedValue={loaded ? choice : null}
          onSelect={onSelect}
          disabled={!loaded}
        />
        {custom && (
          <Input
            type="url"
            variant="compact"
            className="w-64"
            value={draft}
            placeholder={t("spext.modelMirror.placeholder")}
            onChange={(e) => setDraft(e.target.value)}
            onBlur={() => void apply(draft)}
            onKeyDown={(e) => {
              if (e.key === "Enter") void apply(draft);
            }}
          />
        )}
        {error && <p className="text-xs text-warning">{error}</p>}
      </div>
    </SettingContainer>
  );
};

/**
 * 引导里模型下载失败时的一行开关：改从 hf-mirror.com 下载，再点重试。
 * 中国大陆的新用户在这一步还进不了设置页。
 */
export const ModelMirrorHint: React.FC = () => {
  const { t } = useTranslation();
  const { mirror, loaded, save } = useModelMirror();
  if (!loaded) return null;
  const on = !!mirror;
  return (
    <label className="mt-[2px] flex cursor-pointer items-center gap-[6px] text-label text-ink-3">
      <input
        type="checkbox"
        checked={on}
        onChange={() => void save(on ? null : HF_MIRROR)}
      />
      {t("spext.modelMirror.hint")}
    </label>
  );
};
