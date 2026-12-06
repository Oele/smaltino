import { t } from "./i18n";

interface PictureRetryProps {
  slow: boolean;
  onRetry: () => void;
  onOpenOriginal?: () => void;
}

export function PictureRetry({ slow, onRetry, onOpenOriginal }: PictureRetryProps) {
  return (
    <div className="picture-retry">
      <span role="status" className={slow ? "small" : "error-text"}>{slow ? t("This picture is taking longer to load.") : t("This picture could not be loaded.")}</span>
      <div className="picture-retry-actions">
        <button type="button" className="link" onClick={onRetry}>{t("Try again")}</button>
        {onOpenOriginal && <button type="button" className="link" onClick={onOpenOriginal}>{t("Open original")}</button>}
      </div>
    </div>
  );
}
