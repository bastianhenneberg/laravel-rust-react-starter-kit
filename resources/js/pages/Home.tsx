import { PageHeader } from '@/components/page-header';
import { Empty, EmptyDescription, EmptyHeader, EmptyMedia } from '@/components/ui/empty';
import { breadcrumb, useTranslation } from '@/lib/i18n';
import { LayoutGrid } from 'lucide-react';

export default function Home() {
    const { t } = useTranslation();

    return (
        <>
            <PageHeader title={t('No module yet')} />
            <Empty className="border">
                <EmptyHeader>
                    <EmptyMedia variant="icon">
                        <LayoutGrid />
                    </EmptyMedia>
                    <EmptyDescription>{t('No module has been enabled for you yet.')}</EmptyDescription>
                </EmptyHeader>
            </Empty>
        </>
    );
}

Home.layout = breadcrumb('No module yet');
