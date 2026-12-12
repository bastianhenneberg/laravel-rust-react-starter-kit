import { Toaster } from '@/components/ui/sonner';
import { useIsMobile } from '@/hooks/use-mobile';
import { useTranslation } from '@/lib/i18n';
import { router, usePage } from '@inertiajs/react';
import { type ReactNode, useEffect, useState } from 'react';
import { toast } from 'sonner';

// Wraps every page and stays mounted across visits, so a toast survives the redirect after a save.
// A toast comes with the page it is flashed to, or with Inertia's `flash` event after a visit: not
// from every new `flash` object, since a page's deferred props arrive in a second request that
// carries the same flash again. The message is translated with the page it arrives on, so
// "language saved" already speaks the new language...
export default function FeedbackLayout({ children }: { children: ReactNode }) {
    const { flash } = usePage();
    const [arrived, setArrived] = useState(flash);
    const { t } = useTranslation();
    const isMobile = useIsMobile();

    // The first page's flash event hands over the object it already has, which changes nothing.
    useEffect(() => router.on('flash', (event) => setArrived(event.detail.flash)), []);

    useEffect(() => {
        if (arrived.toast) {
            toast[arrived.toast.type](t(arrived.toast.message, arrived.toast.replace));
        }
    }, [arrived]);

    return (
        <>
            {children}
            {/* On a phone a module bar may sit at the bottom, so toasts come from the top... */}
            <Toaster position={isMobile ? 'top-center' : 'bottom-right'} containerAriaLabel={t('app.notifications')} />
        </>
    );
}
