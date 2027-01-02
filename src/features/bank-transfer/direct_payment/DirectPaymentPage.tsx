import { useTranslation } from "react-i18next";
import { SegmentedControl } from "@/ui/components";
import { BankEntryManager } from "../BankEntryManager";
import { AwaitedList } from "./AwaitedList";
import { RecordPaymentModal } from "./RecordPaymentModal";
import { useDirectPaymentPage } from "./useDirectPaymentPage";

/**
 * The page of the direct payments: what waits for one first (DPY-010), those recorded
 * second. Each view keeps its search, and the ticks stay from one to the other (DPY-014).
 */
export function DirectPaymentPage() {
  const { t } = useTranslation("bank");
  const { view, setView, isRecording, setIsRecording, awaited, closeRecorded } =
    useDirectPaymentPage();

  return (
    <>
      <BankEntryManager
        kind="direct"
        viewSwitch={
          <div className="min-w-65 whitespace-nowrap">
            <SegmentedControl
              id="direct-payment-view"
              label={t("transfer.direct.view.label")}
              options={[
                { value: "awaited", label: t("transfer.direct.view.awaited") },
                { value: "recorded", label: t("transfer.direct.view.recorded") },
              ]}
              value={view}
              onChange={setView}
            />
          </div>
        }
        otherView={
          view === "awaited"
            ? {
                count: awaited.kept.length + awaited.list.length + awaited.fromFund.length,
                searchTerm: awaited.searchTerm,
                onSearchChange: awaited.setSearchTerm,
                searchPlaceholder: t("transfer.direct.awaited.search_placeholder"),
                content: <AwaitedList awaited={awaited} onRecord={() => setIsRecording(true)} />,
              }
            : undefined
        }
      />
      {isRecording && (
        <RecordPaymentModal
          awaited={awaited}
          onCancel={() => setIsRecording(false)}
          onRecorded={closeRecorded}
        />
      )}
    </>
  );
}
