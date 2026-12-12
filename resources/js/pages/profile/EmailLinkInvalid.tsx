import { edit } from '@/actions/app/http/handlers/profile';
import { PageHeader } from '@/components/page-header';
import { Button } from '@/components/ui/button';
import { breadcrumb, useTranslation } from '@/lib/i18n';
import { type PageProps } from '@/wayfinder/pages';
import { Link } from '@inertiajs/react';

export default function EmailLinkInvalid({ minutes }: PageProps<'profile/EmailLinkInvalid'>) {
    const { t } = useTranslation();

    return (
        <PageHeader
            title={t('app.email_change.invalid_title')}
            description={t('app.email_change.invalid_description', { minutes })}
            actions={
                <Button asChild>
                    <Link href={edit.url()}>{t('app.email_change.back')}</Link>
                </Button>
            }
        />
    );
}

EmailLinkInvalid.layout = breadcrumb('app.profile.title');
