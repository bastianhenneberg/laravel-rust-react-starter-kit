import { show as home } from '@/actions/app/http/handlers/home';
import { AppLogoIcon } from '@/components/app-logo-icon';
import { Button } from '@/components/ui/button';
import { type TranslationKey, useTranslation } from '@/lib/i18n';
import { Head, Link } from '@inertiajs/react';

interface Props {
    error: {
        status: number;
        message: string;
    };
}

// A status without its own text keeps the framework's message...
const MESSAGES: Partial<Record<number, TranslationKey>> = {
    401: 'app.errors.401',
    403: 'app.errors.403',
    404: 'app.errors.404',
    405: 'app.errors.405',
    429: 'app.errors.429',
    500: 'app.errors.500',
    503: 'app.errors.503',
};

export default function ErrorPage({ error }: Props) {
    const { t } = useTranslation();
    const key = MESSAGES[error.status];
    const message = key ? t(key) : error.message;

    return (
        <>
            <Head title={String(error.status)} />
            <div className="flex min-h-screen items-center justify-center bg-background px-6 text-foreground">
                <main className="flex flex-col items-center gap-6">
                    <AppLogoIcon className="size-10" />
                    <div className="flex items-center gap-4 text-muted-foreground">
                        <span className="border-r border-border pr-4 text-lg font-medium text-foreground">
                            {error.status}
                        </span>
                        <p className="text-sm">{message}</p>
                    </div>
                    <Button variant="outline" asChild>
                        <Link href={home.url()}>{t('app.errors.home')}</Link>
                    </Button>
                </main>
            </div>
        </>
    );
}
