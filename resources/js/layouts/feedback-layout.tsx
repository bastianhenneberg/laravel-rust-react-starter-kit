import { Toaster } from '@/components/ui/sonner';
import { useIsMobile } from '@/hooks/use-mobile';
import { useTranslation } from '@/lib/i18n';
import { usePage } from '@inertiajs/react';
import { type ReactNode, useEffect } from 'react';
import { toast } from 'sonner';

// Wraps every page and stays mounted across visits, so a toast survives the redirect after a save.
// Each visit brings a new `flash` object; the message is translated with the page it arrives on,
// so "language saved" already speaks the new language...
export default function FeedbackLayout({ children }: { children: ReactNode }) {
    const { flash } = usePage();
    const { t } = useTranslation();
    const isMobile = useIsMobile();

    useEffect(() => {
        if (flash.toast) {
            toast[flash.toast.type](t(flash.toast.message, flash.toast.replace));
        }
    }, [flash]);

    return (
        <>
            {children}
            {/* On a phone a module bar may sit at the bottom, so toasts come from the top... */}
            <Toaster position={isMobile ? 'top-center' : 'bottom-right'} containerAriaLabel={t('app.notifications')} />
        </>
    );
}
