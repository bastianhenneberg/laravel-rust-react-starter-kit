import { FormSection } from '@/components/form-section';
import { Button } from '@/components/ui/button';
import { useTranslation } from '@/lib/i18n';
import { type PageProps } from '@/wayfinder/pages';
import { Link } from '@inertiajs/react';

// The agents connected in the browser, for who may use MCP in a build with OAuth while its server is on.
export default function ProfileAgents({ agents }: PageProps<'profile/Edit'>) {
    const { t } = useTranslation();

    if (!agents) {
        return null;
    }

    return (
        <FormSection title={t('app.profile.agents')} description={t('app.profile.agents_hint')}>
            <div>
                <Button variant="outline" asChild>
                    <Link href={agents}>{t('app.profile.agents_open')}</Link>
                </Button>
            </div>
        </FormSection>
    );
}
