import { RiPaletteLine } from "@remixicon/react";
import { CookiesRecoveryCard } from "@/shared/ui/CookiesRecoveryCard";
import { Button } from "@/shared/ui/base/buttons/button";
import { Notification } from "@/shared/ui/base/notification/notification";
import type {
  AutomationProfile,
  ChannelBinding,
  CompositionDocument,
  FrameSource,
  PublicYoutubeAccount,
} from "@/shared/types";
import { cx } from "@/shared/lib/cx";
import { localizeError } from "@/shared/lib/errorLocalization";
import React, { useState } from "react";
import { useClipRows } from "./useClipRows";
import { useClipImport } from "./useClipImport";
import { useRowMedia } from "./useRowMedia";
import { useEnqueue } from "./useEnqueue";
import { ClipCard } from "@/features/studio/clip/ClipCard";
import type { ClipContext } from "@/features/studio/clip/clipContext";
import { ProfileStrip } from "./ProfileStrip";
import { BulkImportPanel } from "./BulkImportPanel";
import { StartBar } from "./StartBar";

interface Props {
  onSources: (sources: FrameSource[]) => void;
  onEditFrame: (id: string) => void;
  onOpenTemplateStudio: () => void;
  profiles: AutomationProfile[];
  onOpenProfiles: (editId?: string | null) => void;
  applyProfileSignal?: { profile: AutomationProfile; nonce: number } | null;
  hasLiveDock?: boolean;
  compositions: CompositionDocument[];
  bindings: ChannelBinding[];
  accounts: PublicYoutubeAccount[];
  onConnectYoutube: () => void;
  onNotify: (msg: string) => void;
  onJobsQueued: () => void;
}

export const DiscoverPage: React.FC<Props> = ({
  compositions,
  bindings,
  accounts,
  profiles,
  onOpenProfiles,
  onOpenTemplateStudio,
  applyProfileSignal,
  hasLiveDock = false,
  onConnectYoutube,
  onNotify,
  onJobsQueued,
  onSources,
  onEditFrame,
}) => {
  const [error, setError] = useState<string | null>(null);
  const [successMsg, setSuccessMsg] = useState<string | null>(null);
  const cards = useClipRows({
    compositions,
    bindings,
    accounts,
    profiles,
    applyProfileSignal,
    onSources,
    onNotify,
    setError,
  });
  const imports = useClipImport({ cards, accounts, profiles, onNotify, setError });
  const media = useRowMedia({ cards, onNotify, setError, setSuccessMsg });
  const { rows, quality, setQuality, silenceModeId, setSilenceModeId } = cards;
  const { enqueuing, handleStartAll } = useEnqueue({
    rows,
    setRows: cards.setRows,
    accounts,
    quality,
    silenceModeId,
    makeDefaultRow: cards.makeDefaultRow,
    setError,
    onJobsQueued,
  });
  const { dragOverStudio, setDragOverStudio, handleStudioDrop } = imports;

  const studio: ClipContext = {
    ...media,
    updateRow: cards.updateRow,
    removeRow: cards.removeRow,
    addClipFromSameVideo: cards.addClipFromSameVideo,
    handleSelectRowChannel: cards.handleSelectRowChannel,
    handleSmartPasteIntoRow: imports.handleSmartPasteIntoRow,
    applyImportedClips: imports.applyImportedClips,
    accounts,
    compositions,
    rowCount: rows.length,
    onNotify,
    onConnectYoutube,
    onEditFrame,
    setError,
  };

  const localizedErr = error ? localizeError(error) : null;

  const filledCount = rows.filter((r) =>
    r.sourceKind === "local" ? r.localFilePath.trim().length > 0 : r.url.trim().length > 0,
  ).length;

  return (
    <div
      onDragOver={(e) => {
        e.preventDefault();
        if (!dragOverStudio) setDragOverStudio(true);
      }}
      onDragLeave={(e) => {
        if (e.currentTarget === e.target) setDragOverStudio(false);
      }}
      onDrop={handleStudioDrop}
      className={cx(
        "mx-auto max-w-4xl space-y-5 transition-shadow",
        hasLiveDock ? "pb-24" : "pb-6",
        dragOverStudio && "rounded-3xl ring-2 ring-accent-500 ring-offset-4",
      )}
    >
      {/* Studio Header */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-title-1-semibold text-text-primary">استوديو المقاطع والأوتوميشن</h1>
          <p className="text-body-2-regular text-text-secondary">
            أضف روابط يوتيوب أو ملفات جهازك، حدد التوقيت، وابدأ.
          </p>
        </div>
        <Button
          type="button"
          variant="secondary"
          size="small"
          leadingIcon={RiPaletteLine}
          data-testid="open-template-studio-btn"
          onClick={onOpenTemplateStudio}
        >
          تصميم القوالب ({compositions.length})
        </Button>
      </div>
      <ProfileStrip
        profiles={profiles}
        selectedProfileId={cards.selectedProfileId}
        applyProfileToAllRows={cards.applyProfileToAllRows}
        onOpenProfiles={onOpenProfiles}
      />

      {/* Error / Cookies Recovery */}
      {localizedErr && (
        <div className="space-y-2.5">
          {localizedErr.isBotCheck ? (
            <CookiesRecoveryCard
              onNotify={onNotify}
              actionLabel="متابعة العمل"
              onResolved={() => {
                setError(null);
                setSuccessMsg("تم تفعيل كوكيز يوتيوب. يمكنك المتابعة الآن.");
              }}
            />
          ) : (
            <Notification
              status="error"
              title={localizedErr.friendly}
              dismissible
              onDismiss={() => setError(null)}
            />
          )}
        </div>
      )}

      {successMsg && (
        <Notification
          status="success"
          title={successMsg}
          dismissible
          onDismiss={() => setSuccessMsg(null)}
        />
      )}

      {/* Clip Cards List */}
      <div className="space-y-4" data-testid="clip-rows-list">
        {rows.map((row, idx) => (
          <ClipCard key={row.id} row={row} idx={idx} studio={studio} />
        ))}
      </div>

      <BulkImportPanel addNewVideoRow={cards.addNewVideoRow} imports={imports} />

      <StartBar
        quality={quality}
        setQuality={setQuality}
        silenceModeId={silenceModeId}
        setSilenceModeId={setSilenceModeId}
        enqueuing={enqueuing}
        filledCount={filledCount}
        onStart={handleStartAll}
      />
    </div>
  );
};
