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

// A status without its own text keeps the framework's message.
const MESSAGES: Partial<Record<number, TranslationKey>> = {
    401: 'Please sign in.',
    403: "You don't have permission to do that.",
    404: "This page doesn't exist.",
    405: "This action isn't possible here.",
    429: 'Too many requests. Please wait a moment.',
    500: 'Something went wrong on the server.',
    503: 'The service is unavailable right now. Please try again shortly.',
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
                        <Link href={home.url()}>{t('Go to the start page')}</Link>
                    </Button>
                </main>
            </div>
        </>
    );
}
