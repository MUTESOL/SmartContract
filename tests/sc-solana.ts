import * as anchor from "@coral-xyz/anchor";
import { Program } from "@coral-xyz/anchor";
import { ScSolana } from "../target/types/sc_solana";
import { PublicKey, Keypair, SystemProgram, LAMPORTS_PER_SOL } from "@solana/web3.js";
import {
  TOKEN_PROGRAM_ID,
  ASSOCIATED_TOKEN_PROGRAM_ID,
  createMint,
  getOrCreateAssociatedTokenAccount,
  mintTo,
} from "@solana/spl-token";
import { assert } from "chai";

describe("StackSave Solana", () => {
  // Configure the client to use the local cluster
  const provider = anchor.AnchorProvider.env();
  anchor.setProvider(provider);

  const program = anchor.workspace.ScSolana as Program<ScSolana>;
  const connection = provider.connection;
  const wallet = provider.wallet as anchor.Wallet;

  // Test accounts
  let authority: Keypair;
  let treasury: Keypair;
  let rewardPool: Keypair;
  let user: Keypair;

  // Token mints
  let usdcMint: PublicKey;
  let sUsdcMint: PublicKey;

  // PDAs
  let globalState: PublicKey;
  let currencyConfig: PublicKey;
  let userAccount: PublicKey;
  let goalAccount: PublicKey;

  const CURRENCY_ID_USDC = 1;
  const EARLY_WITHDRAWAL_PENALTY_BPS = 200; // 2%

  before(async () => {
    // Setup test accounts
    authority = wallet.payer;
    treasury = Keypair.generate();
    rewardPool = Keypair.generate();
    user = Keypair.generate();

    // Airdrop SOL to user
    const airdropSig = await connection.requestAirdrop(
      user.publicKey,
      2 * LAMPORTS_PER_SOL
    );
    await connection.confirmTransaction(airdropSig);

    // Create USDC mint (mock)
    usdcMint = await createMint(
      connection,
      wallet.payer,
      authority.publicKey,
      null,
      6 // USDC has 6 decimals
    );

    // Derive PDAs
    [globalState] = PublicKey.findProgramAddressSync(
      [Buffer.from("global_state")],
      program.programId
    );

    [sUsdcMint] = PublicKey.findProgramAddressSync(
      [Buffer.from("savings_mint"), Buffer.from([CURRENCY_ID_USDC])],
      program.programId
    );

    [currencyConfig] = PublicKey.findProgramAddressSync(
      [Buffer.from("currency"), Buffer.from([CURRENCY_ID_USDC])],
      program.programId
    );

    [userAccount] = PublicKey.findProgramAddressSync(
      [Buffer.from("user"), user.publicKey.toBuffer()],
      program.programId
    );
  });

  describe("Protocol Initialization", () => {
    it("Initializes the protocol", async () => {
      const tx = await program.methods
        .initialize(EARLY_WITHDRAWAL_PENALTY_BPS)
        .accounts({
          globalState,
          authority: authority.publicKey,
          treasury: treasury.publicKey,
          rewardPool: rewardPool.publicKey,
          systemProgram: SystemProgram.programId,
        })
        .rpc();

      console.log("Initialize transaction:", tx);

      // Fetch and verify global state
      const globalStateAccount = await program.account.globalState.fetch(
        globalState
      );
      assert.equal(
        globalStateAccount.authority.toString(),
        authority.publicKey.toString()
      );
      assert.equal(
        globalStateAccount.treasury.toString(),
        treasury.publicKey.toString()
      );
      assert.equal(
        globalStateAccount.rewardPool.toString(),
        rewardPool.publicKey.toString()
      );
      assert.equal(
        globalStateAccount.earlyWithdrawalPenaltyBps,
        EARLY_WITHDRAWAL_PENALTY_BPS
      );
    });

    it("Initializes savings token mint", async () => {
      const tx = await program.methods
        .initializeSavingsMint(6)
        .accounts({
          savingsTokenMint: sUsdcMint,
          globalState,
          payer: authority.publicKey,
          tokenProgram: TOKEN_PROGRAM_ID,
          systemProgram: SystemProgram.programId,
          rent: anchor.web3.SYSVAR_RENT_PUBKEY,
        })
        .rpc();

      console.log("Initialize savings mint transaction:", tx);
    });

    it("Adds USDC currency", async () => {
      const tx = await program.methods
        .addCurrency(
          CURRENCY_ID_USDC,
          "USDC",
          600, // 6% Lite APY
          800, // 8% Pro Low APY
          1250, // 12.5% Pro Medium APY
          1750 // 17.5% Pro High APY
        )
        .accounts({
          globalState,
          currencyConfig,
          baseTokenMint: usdcMint,
          savingsTokenMint: sUsdcMint,
          authority: authority.publicKey,
          systemProgram: SystemProgram.programId,
        })
        .rpc();

      console.log("Add currency transaction:", tx);

      // Verify currency config
      const currencyConfigAccount =
        await program.account.currencyConfig.fetch(currencyConfig);
      assert.equal(currencyConfigAccount.currencyId, CURRENCY_ID_USDC);
      assert.equal(currencyConfigAccount.name, "USDC");
      assert.equal(currencyConfigAccount.liteApyBps, 600);
      assert.equal(currencyConfigAccount.proLowApyBps, 800);
      assert.equal(currencyConfigAccount.proMediumApyBps, 1250);
      assert.equal(currencyConfigAccount.proHighApyBps, 1750);
    });
  });

  describe("User Operations", () => {
    it("Initializes user account", async () => {
      const tx = await program.methods
        .initializeUser()
        .accounts({
          userAccount,
          owner: user.publicKey,
          systemProgram: SystemProgram.programId,
        })
        .signers([user])
        .rpc();

      console.log("Initialize user transaction:", tx);

      // Verify user account
      const userAccountData = await program.account.userAccount.fetch(
        userAccount
      );
      assert.equal(
        userAccountData.owner.toString(),
        user.publicKey.toString()
      );
      assert.equal(userAccountData.totalGoalsCreated.toNumber(), 0);
      assert.equal(userAccountData.activeGoalsCount, 0);
    });

    it("Creates a savings goal (Lite mode)", async () => {
      const goalId = 0;
      [goalAccount] = PublicKey.findProgramAddressSync(
        [
          Buffer.from("goal"),
          user.publicKey.toBuffer(),
          Buffer.from(new anchor.BN(goalId).toArray("le", 8)),
        ],
        program.programId
      );

      const nftMint = Keypair.generate().publicKey;

      const tx = await program.methods
        .createGoal(
          "Emergency Fund",
          new anchor.BN(1000 * 1e6), // 1000 USDC
          90, // 90 days
          { lite: {} },
          { low: {} }
        )
        .accounts({
          userAccount,
          goalAccount,
          currencyConfig,
          nftMint,
          owner: user.publicKey,
          systemProgram: SystemProgram.programId,
        })
        .signers([user])
        .rpc();

      console.log("Create goal transaction:", tx);

      // Verify goal account
      const goalAccountData = await program.account.goalAccount.fetch(
        goalAccount
      );
      assert.equal(goalAccountData.goalName, "Emergency Fund");
      assert.equal(goalAccountData.targetAmount.toNumber(), 1000 * 1e6);
      assert.equal(goalAccountData.currentAmount.toNumber(), 0);
    });

    it("Deposits to goal with first-time bonus", async () => {
      // Setup: Mint USDC to user and create associated token accounts
      const userTokenAccount = await getOrCreateAssociatedTokenAccount(
        connection,
        wallet.payer,
        usdcMint,
        user.publicKey
      );

      await mintTo(
        connection,
        wallet.payer,
        usdcMint,
        userTokenAccount.address,
        authority,
        500 * 1e6 // 500 USDC
      );

      const vaultTokenAccount = await getOrCreateAssociatedTokenAccount(
        connection,
        wallet.payer,
        usdcMint,
        globalState,
        true
      );

      const userSavingsTokenAccount = await getOrCreateAssociatedTokenAccount(
        connection,
        wallet.payer,
        sUsdcMint,
        user.publicKey
      );

      const depositAmount = new anchor.BN(100 * 1e6); // 100 USDC

      const tx = await program.methods
        .deposit(depositAmount)
        .accounts({
          globalState,
          goalAccount,
          currencyConfig,
          userTokenAccount: userTokenAccount.address,
          vaultTokenAccount: vaultTokenAccount.address,
          savingsTokenMint: sUsdcMint,
          userSavingsTokenAccount: userSavingsTokenAccount.address,
          owner: user.publicKey,
          tokenProgram: TOKEN_PROGRAM_ID,
          associatedTokenProgram: ASSOCIATED_TOKEN_PROGRAM_ID,
        })
        .signers([user])
        .rpc();

      console.log("Deposit transaction:", tx);

      // Verify goal was updated
      const goalAccountData = await program.account.goalAccount.fetch(
        goalAccount
      );
      assert.equal(goalAccountData.principal.toNumber(), 100 * 1e6);
      assert.equal(goalAccountData.totalDeposits, 1);

      // First-time bonus: 3% of 100 USDC = 3 USDC
      // User should have 103 sUSDC (100 deposit + 3 bonus)
      const savingsBalance = await connection.getTokenAccountBalance(
        userSavingsTokenAccount.address
      );
      assert.equal(savingsBalance.value.amount, "103000000");
    });
  });

  describe("Faucet", () => {
    let faucetConfig: PublicKey;
    let userFaucetAccount: PublicKey;

    before(() => {
      [faucetConfig] = PublicKey.findProgramAddressSync(
        [Buffer.from("faucet"), usdcMint.toBuffer()],
        program.programId
      );

      [userFaucetAccount] = PublicKey.findProgramAddressSync(
        [
          Buffer.from("faucet_user"),
          user.publicKey.toBuffer(),
          usdcMint.toBuffer(),
        ],
        program.programId
      );
    });

    it("Initializes faucet", async () => {
      const amountPerClaim = new anchor.BN(1000 * 1e6); // 1000 USDC
      const cooldownPeriod = new anchor.BN(3600); // 1 hour
      const maxClaimsPerDay = 10;

      const tx = await program.methods
        .initializeFaucet(amountPerClaim, cooldownPeriod, maxClaimsPerDay)
        .accounts({
          faucetConfig,
          tokenMint: usdcMint,
          authority: authority.publicKey,
          systemProgram: SystemProgram.programId,
        })
        .rpc();

      console.log("Initialize faucet transaction:", tx);

      const faucetConfigAccount = await program.account.faucetConfig.fetch(
        faucetConfig
      );
      assert.equal(
        faucetConfigAccount.amountPerClaim.toNumber(),
        1000 * 1e6
      );
    });

    it("Initializes user faucet account", async () => {
      const tx = await program.methods
        .initializeFaucetUser()
        .accounts({
          userFaucetAccount,
          faucetConfig,
          owner: user.publicKey,
          systemProgram: SystemProgram.programId,
        })
        .signers([user])
        .rpc();

      console.log("Initialize user faucet transaction:", tx);
    });

    it("Claims tokens from faucet", async () => {
      const userTokenAccount = await getOrCreateAssociatedTokenAccount(
        connection,
        wallet.payer,
        usdcMint,
        user.publicKey
      );

      const balanceBefore = await connection.getTokenAccountBalance(
        userTokenAccount.address
      );

      const tx = await program.methods
        .claimTokens()
        .accounts({
          userFaucetAccount,
          faucetConfig,
          tokenMint: usdcMint,
          userTokenAccount: userTokenAccount.address,
          owner: user.publicKey,
          tokenProgram: TOKEN_PROGRAM_ID,
        })
        .signers([user])
        .rpc();

      console.log("Claim tokens transaction:", tx);

      const balanceAfter = await connection.getTokenAccountBalance(
        userTokenAccount.address
      );

      // Verify 1000 USDC was claimed
      assert.equal(
        parseInt(balanceAfter.value.amount) - parseInt(balanceBefore.value.amount),
        1000 * 1e6
      );
    });
  });

  describe("Withdrawals", () => {
    it("Cannot withdraw before deadline", async () => {
      try {
        const userTokenAccount = await getOrCreateAssociatedTokenAccount(
          connection,
          wallet.payer,
          usdcMint,
          user.publicKey
        );

        const vaultTokenAccount = await getOrCreateAssociatedTokenAccount(
          connection,
          wallet.payer,
          usdcMint,
          globalState,
          true
        );

        const userSavingsTokenAccount =
          await getOrCreateAssociatedTokenAccount(
            connection,
            wallet.payer,
            sUsdcMint,
            user.publicKey
          );

        await program.methods
          .withdrawCompleted()
          .accounts({
            globalState,
            userAccount,
            goalAccount,
            currencyConfig,
            userTokenAccount: userTokenAccount.address,
            vaultTokenAccount: vaultTokenAccount.address,
            savingsTokenMint: sUsdcMint,
            userSavingsTokenAccount: userSavingsTokenAccount.address,
            owner: user.publicKey,
            tokenProgram: TOKEN_PROGRAM_ID,
          })
          .signers([user])
          .rpc();

        assert.fail("Should have thrown error");
      } catch (err) {
        assert.include(err.toString(), "DeadlineNotReached");
      }
    });

    it("Allows early withdrawal with penalty", async () => {
      const userTokenAccount = await getOrCreateAssociatedTokenAccount(
        connection,
        wallet.payer,
        usdcMint,
        user.publicKey
      );

      const vaultTokenAccount = await getOrCreateAssociatedTokenAccount(
        connection,
        wallet.payer,
        usdcMint,
        globalState,
        true
      );

      const rewardPoolTokenAccount = await getOrCreateAssociatedTokenAccount(
        connection,
        wallet.payer,
        usdcMint,
        rewardPool.publicKey
      );

      const treasuryTokenAccount = await getOrCreateAssociatedTokenAccount(
        connection,
        wallet.payer,
        usdcMint,
        treasury.publicKey
      );

      const userSavingsTokenAccount = await getOrCreateAssociatedTokenAccount(
        connection,
        wallet.payer,
        sUsdcMint,
        user.publicKey
      );

      const balanceBefore = await connection.getTokenAccountBalance(
        userTokenAccount.address
      );

      const tx = await program.methods
        .withdrawEarly()
        .accounts({
          globalState,
          userAccount,
          goalAccount,
          currencyConfig,
          userTokenAccount: userTokenAccount.address,
          vaultTokenAccount: vaultTokenAccount.address,
          rewardPoolTokenAccount: rewardPoolTokenAccount.address,
          treasuryTokenAccount: treasuryTokenAccount.address,
          savingsTokenMint: sUsdcMint,
          userSavingsTokenAccount: userSavingsTokenAccount.address,
          owner: user.publicKey,
          tokenProgram: TOKEN_PROGRAM_ID,
        })
        .signers([user])
        .rpc();

      console.log("Early withdrawal transaction:", tx);

      const balanceAfter = await connection.getTokenAccountBalance(
        userTokenAccount.address
      );

      // Verify funds were withdrawn (with 2% penalty)
      // Original: 100 USDC, Penalty: 2 USDC, Received: 98 USDC
      const withdrawn = parseInt(balanceAfter.value.amount) - parseInt(balanceBefore.value.amount);
      assert.approximately(withdrawn, 98 * 1e6, 100000); // Allow small variance for interest
    });
  });
});
