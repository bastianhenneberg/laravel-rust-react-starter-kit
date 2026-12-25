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
            title={t('Invalid link')}
            description={t(
                'This link has expired, was changed, belongs to another account, or the change is already done or discarded. A link works for :minutes minutes; you can send a new one from your profile.',
                { minutes },
            )}
            actions={
                <Button asChild>
                    <Link href={edit.url()}>{t('Back to profile')}</Link>
                </Button>
            }
        />
    );
}

EmailLinkInvalid.layout = breadcrumb('Profile');
