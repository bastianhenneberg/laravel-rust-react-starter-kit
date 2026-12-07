import { Alert, AlertDescription } from '@/components/ui/alert';
import { useTranslation } from '@/lib/i18n';
import { Lock } from 'lucide-react';

// An account that holds more than whoever looks at it can only be looked at: it says which permissions they lack.
export function LockedNotice({ lacking, tip }: { lacking: string[]; tip?: string }) {
    const { t, locale } = useTranslation();

    return (
        <Alert>
            <Lock aria-hidden />
            <AlertDescription>
                <p>{t('app.users.locked')}</p>
                <p>{t('app.users.locked_lacking', { permissions: new Intl.ListFormat(locale).format(lacking) })}</p>
                {tip && <p className="text-muted-foreground">{tip}</p>}
            </AlertDescription>
        </Alert>
    );
}
