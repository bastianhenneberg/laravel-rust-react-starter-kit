import { Alert, AlertDescription } from '@/components/ui/alert';
import { useTranslation } from '@/lib/i18n';
import { RefreshCw } from 'lucide-react';

/** Above a form whose page came anew with what someone else changed. */
export function ChangedMeanwhileNotice() {
    const { t } = useTranslation();

    return (
        <Alert>
            <RefreshCw aria-hidden />
            <AlertDescription>
                {t("Someone changed this meanwhile. What you didn't change shows how it is now.")}
            </AlertDescription>
        </Alert>
    );
}
