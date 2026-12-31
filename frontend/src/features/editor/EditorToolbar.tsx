import React, { useRef, useState } from "react";
import {
  RiAddLine,
  RiArrowGoBackLine,
  RiArrowGoForwardLine,
  RiArrowRightLine,
  RiCameraLine,
  RiCheckLine,
  RiDeleteBinLine,
  RiDownload2Line,
  RiFileCopyLine,
  RiFolderOpenLine,
  RiMore2Fill,
  RiSave3Line,
  RiUpload2Line,
} from "@remixicon/react";
import { Chip } from "@/shared/ui/base/badges/chip";
import { Button } from "@/shared/ui/base/buttons/button";
import {
  Dropdown,
  DropdownDivider,
  DropdownGroup,
  DropdownItem,
  DropdownPopover,
  DropdownTrigger,
} from "@/shared/ui/base/dropdown/dropdown";
import { SegmentedControl, SegmentedControlItem } from "@/shared/ui/base/segmented-control/segmented-control";
import { Spinner } from "@/shared/ui/base/spinner/spinner";
import type { CompositionDocument } from "@/shared/types";

export const ASPECT_PRESETS = [
  { id: "16:9", label: "16:9", title: "يوتيوب أفقي (1920×1080)", width: 1920, height: 1080 },
  { id: "9:16", label: "9:16", title: "شورتس / ريلز (1080×1920)", width: 1080, height: 1920 },
  { id: "1:1", label: "1:1", title: "مربع (1080×1080)", width: 1080, height: 1080 },
] as const;

interface Props {
  compositions: CompositionDocument[];
  doc: CompositionDocument;
  dirty: boolean;
  canUndo: boolean;
  canRedo: boolean;
  saving: boolean;
  previewLoading: boolean;
  hasSource: boolean;
  blockPreview: boolean;
  nameInputRef?: React.RefObject<HTMLInputElement>;
  onBackToStudio?: () => void;
  onSelectComposition: (templateId: string) => void;
  onNewComposition: () => void;
  onDuplicateComposition: () => void;
  onDeleteComposition: () => void;
  onChangeName: (name: string) => void;
  onBeginInteraction: () => void;
  onCommitInteraction: () => void;
  onSelectAspect: (width: number, height: number) => void;
  onUndo: () => void;
  onRedo: () => void;
  onAuthoritativePreview: () => void;
  onSave: () => void;
  onExportJson: () => void;
  onImportJson: (file: File) => void;
}

export const EditorToolbar: React.FC<Props> = ({
  compositions,
  doc,
  dirty,
  canUndo,
  canRedo,
  saving,
  previewLoading,
  hasSource,
  blockPreview,
  nameInputRef,
  onBackToStudio,
  onSelectComposition,
  onNewComposition,
  onDuplicateComposition,
  onDeleteComposition,
  onChangeName,
  onBeginInteraction,
  onCommitInteraction,
  onSelectAspect,
  onUndo,
  onRedo,
  onAuthoritativePreview,
  onSave,
  onExportJson,
  onImportJson,
}) => {
  const importRef = useRef<HTMLInputElement | null>(null);
  const [switcherOpen, setSwitcherOpen] = useState(false);
  const [moreOpen, setMoreOpen] = useState(false);

  const activeAspectId =
    ASPECT_PRESETS.find((p) => p.width === doc.canvas.width && p.height === doc.canvas.height)?.id ??
    "16:9";

  return (
    <div
      data-testid="studio-toolbar"
      className="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-border-button-default bg-background-primary-default px-3.5 py-2.5 shadow-xs"
    >
      {/* ZONE 1 (Start): Back + Template Switcher + Quick New + Name + Save Status */}
      <div className="flex min-w-0 flex-wrap items-center gap-2">
        {onBackToStudio && (
          <Button
            type="button"
            variant="ghost"
            size="small"
            data-testid="back-to-studio-btn"
            leadingIcon={RiArrowRightLine}
            onClick={onBackToStudio}
          >
            الاستوديو
          </Button>
        )}

        <Dropdown isOpen={switcherOpen} onOpenChange={setSwitcherOpen}>
          <DropdownTrigger
            data-testid="template-switcher-btn"
            className="inline-flex h-8 items-center gap-1.5 rounded-lg border border-border-button-default bg-background-secondary-default px-2.5 text-caption-1-semibold text-text-primary transition-colors hover:bg-background-primary-hover"
          >
            <RiFolderOpenLine className="size-4 text-accent-600" aria-hidden />
            <span>قوالبي ({compositions.length})</span>
          </DropdownTrigger>
          <DropdownPopover
            aria-label="قائمة القوالب المحفوظة"
            data-testid="template-switcher-menu"
            placement="bottom start"
            variant="compact"
            className="w-64"
          >
            <DropdownItem
              data-testid="new-template-btn"
              onSelect={() => {
                setSwitcherOpen(false);
                onNewComposition();
              }}
              className="text-accent-600"
            >
              <RiAddLine className="size-4 shrink-0" aria-hidden />
              <span>إنشاء قالب جديد</span>
            </DropdownItem>
            {compositions.length > 0 && (
              <>
                <DropdownDivider />
                <DropdownGroup label="القوالب المحفوظة" className="max-h-60 overflow-y-auto">
                  {compositions.map((c) => {
                    const active = c.templateId === doc.templateId;
                    const ratio =
                      ASPECT_PRESETS.find((p) => p.width === c.canvas.width && p.height === c.canvas.height)
                        ?.label ?? `${c.canvas.width}×${c.canvas.height}`;
                    return (
                      <DropdownItem
                        key={c.templateId}
                        selected={active}
                        onSelect={() => {
                          setSwitcherOpen(false);
                          onSelectComposition(c.templateId);
                        }}
                      >
                        <span className="min-w-0 flex-1 truncate text-start">{c.name}</span>
                        <span className="flex shrink-0 items-center gap-1.5">
                          <span dir="ltr" className="font-mono text-caption-1-regular text-text-tertiary tabular-nums">
                            {ratio}
                          </span>
                          {active && <RiCheckLine className="size-4 text-accent-600" aria-hidden />}
                        </span>
                      </DropdownItem>
                    );
                  })}
                </DropdownGroup>
              </>
            )}
          </DropdownPopover>
        </Dropdown>

        <Button
          type="button"
          variant="secondary"
          size="small"
          data-testid="quick-new-template-btn"
          leadingIcon={RiAddLine}
          onClick={onNewComposition}
          title="إنشاء قالب جديد"
        >
          جديد
        </Button>

        <input
          ref={nameInputRef}
          type="text"
          data-testid="template-name-input"
          value={doc.name}
          onFocus={onBeginInteraction}
          onBlur={onCommitInteraction}
          onChange={(e) => onChangeName(e.target.value)}
          placeholder="اكتب اسم القالب..."
          className="h-8 w-40 rounded-lg border border-border-button-default bg-background-primary-default px-2.5 text-body-2-semibold text-text-primary outline-none transition-colors placeholder:text-text-tertiary focus:border-accent-500 focus:ring-2 focus:ring-border-focus-ring sm:w-48"
        />

        {dirty ? (
          <Chip variant="bold" color="yellow" data-testid="unsaved-badge">
            غير محفوظ
          </Chip>
        ) : (
          doc.templateId && (
            <Chip variant="caption" color="lime" className="gap-1">
              <RiCheckLine className="size-3.5" aria-hidden />
              محفوظ
            </Chip>
          )
        )}
      </div>

      {/* ZONE 2 (Center): Aspect Ratio + Undo/Redo */}
      <div className="flex items-center gap-2.5">
        <div dir="ltr">
          <SegmentedControl
            aria-label="نسبة أبعاد القالب"
            selectedKeys={new Set([activeAspectId])}
            onSelectionChange={(keys) => {
              const first = [...keys][0];
              const preset = ASPECT_PRESETS.find((p) => p.id === String(first));
              if (preset) onSelectAspect(preset.width, preset.height);
            }}
          >
            {ASPECT_PRESETS.map((p) => (
              <SegmentedControlItem key={p.id} id={p.id} data-testid={`aspect-${p.id}`} aria-label={p.title}>
                <span className="font-mono text-caption-1-semibold tabular-nums">{p.label}</span>
              </SegmentedControlItem>
            ))}
          </SegmentedControl>
        </div>

        <div className="flex items-center gap-1">
          <Button
            type="button"
            variant="secondary"
            size="small"
            iconOnly
            data-testid="undo-btn"
            disabled={!canUndo}
            onClick={onUndo}
            aria-label="تراجع"
            title="تراجع (Ctrl+Z)"
            leadingIcon={RiArrowGoBackLine}
          />
          <Button
            type="button"
            variant="secondary"
            size="small"
            iconOnly
            data-testid="redo-btn"
            disabled={!canRedo}
            onClick={onRedo}
            aria-label="إعادة"
            title="إعادة (Ctrl+Y)"
            leadingIcon={RiArrowGoForwardLine}
          />
        </div>
      </div>

      {/* ZONE 3 (End): Preview + Primary Save + Overflow Menu */}
      <div className="flex items-center gap-2">
        <Button
          type="button"
          variant="secondary"
          size="small"
          data-testid="authoritative-preview-btn"
          disabled={previewLoading || blockPreview}
          onClick={onAuthoritativePreview}
          leadingIcon={previewLoading ? undefined : RiCameraLine}
        >
          {previewLoading && <Spinner size="xs" />}
          {hasSource ? "معاينة النتيجة النهائية" : "معاينة تجريبية"}
        </Button>

        <Button
          type="button"
          variant="primary"
          size="small"
          data-testid="save-template-btn"
          disabled={saving}
          onClick={onSave}
          leadingIcon={saving ? undefined : RiSave3Line}
        >
          {saving && <Spinner size="xs" />}
          حفظ القالب
        </Button>

        <Dropdown isOpen={moreOpen} onOpenChange={setMoreOpen}>
          <DropdownTrigger
            data-testid="toolbar-more-btn"
            aria-label="خيارات إضافية للقالب"
            className="inline-flex size-8 items-center justify-center rounded-lg border border-border-button-default bg-background-primary-default text-text-secondary transition-colors hover:bg-background-primary-hover hover:text-text-primary"
          >
            <RiMore2Fill className="size-4" aria-hidden />
          </DropdownTrigger>
          <DropdownPopover
            aria-label="خيارات القالب"
            data-testid="toolbar-more-menu"
            placement="bottom end"
            variant="compact"
            className="w-48"
          >
            <DropdownItem
              data-testid="duplicate-template-btn"
              onSelect={() => {
                setMoreOpen(false);
                onDuplicateComposition();
              }}
            >
              <RiFileCopyLine className="size-4 shrink-0 text-foreground-icon-secondary" aria-hidden />
              <span>تكرار القالب</span>
            </DropdownItem>
            <DropdownItem
              onSelect={() => {
                setMoreOpen(false);
                onExportJson();
              }}
            >
              <RiDownload2Line className="size-4 shrink-0 text-foreground-icon-secondary" aria-hidden />
              <span>تصدير JSON</span>
            </DropdownItem>
            <DropdownItem
              onSelect={() => {
                setMoreOpen(false);
                importRef.current?.click();
              }}
            >
              <RiUpload2Line className="size-4 shrink-0 text-foreground-icon-secondary" aria-hidden />
              <span>استيراد JSON</span>
            </DropdownItem>
            {doc.templateId && (
              <>
                <DropdownDivider />
                <DropdownItem
                  data-testid="delete-template-btn"
                  onSelect={() => {
                    setMoreOpen(false);
                    onDeleteComposition();
                  }}
                  className="text-status-rose-text hover:bg-status-rose-background"
                >
                  <RiDeleteBinLine className="size-4 shrink-0" aria-hidden />
                  <span>حذف القالب</span>
                </DropdownItem>
              </>
            )}
          </DropdownPopover>
        </Dropdown>

        <input
          ref={importRef}
          type="file"
          accept="application/json,.json"
          className="hidden"
          onChange={(e) => {
            const f = e.target.files?.[0];
            if (f) onImportJson(f);
            e.target.value = "";
          }}
        />
      </div>
    </div>
  );
};
