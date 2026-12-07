import PackageUi from '@/components/package-ui';
import { type OwnTokens } from '@/wayfinder/pages';
import { McpActionsSection } from '@/vendor/mcp-access/components/McpActions';
import { McpTokensSection } from '@/vendor/mcp-access/components/McpTokens';

// Loaded on its own, only for who may use MCP: the packages' tables would otherwise weigh on every profile.
export default function ProfileMcp({ mcp }: { mcp: OwnTokens }) {
    return (
        <PackageUi>
            <McpTokensSection mcp={mcp} />
            <McpActionsSection actions={mcp.actions} />
        </PackageUi>
    );
}
