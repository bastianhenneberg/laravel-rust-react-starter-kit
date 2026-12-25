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
        <FormSection
            title={t('Connected agents')}
            description={t(
                'Agents such as Claude Code that you connected in the browser. See what each may do, and disconnect it.',
            )}
        >
            <div>
                <Button variant="outline" asChild>
                    <Link href={agents}>{t('Open connected agents')}</Link>
                </Button>
            </div>
        </FormSection>
    );
}
